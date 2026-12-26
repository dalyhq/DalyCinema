import AVFoundation
import Observation
import QuartzCore
import SwiftUI
#if os(macOS)
import IOKit.ps
#endif

#if os(macOS)
typealias PlatformView = NSView
#else
typealias PlatformView = UIView
#endif

/// Улучшение картинки в плеере: кадр видео → сеть → слой поверх обычного. Правила — docs/upscale.md.
///
/// Обычный слой живёт под нашим всегда: он виден, пока первый кадр не готов, и по AirPlay, в «картинке в картинке» и в HDR.
@MainActor @Observable
final class Upscaler {
    /// Что сейчас рисуем: статистике и подписи у «Авто»
    struct Now: Equatable {
        var net: UpscaleNet
        var clean: Bool
        var from: CGSize
        var to: CGSize
        var ms: Double
    }
    private(set) var now: Now?
    /// Почему работать нечему
    private(set) var why: Upscale.Block?
    @ObservationIgnored let view = UpscaleView()

    @ObservationIgnored private weak var model: PlayerModel?
    @ObservationIgnored private var output: AVPlayerItemVideoOutput?
    @ObservationIgnored private weak var item: AVPlayerItem?
    @ObservationIgnored private var queue: (any MTLCommandQueue)?
    @ObservationIgnored private var gpu: (file: String, net: UpscaleNet, work: UpscaleGPU)?
    /// Сеть, которая собирается, и сама сборка
    @ObservationIgnored private var building: (file: String, task: Task<Void, Never>)?
    @ObservationIgnored private var measuring = false
    /// Последний кадр: на паузе перерисовываем его сами
    @ObservationIgnored private var last: (pixels: CVPixelBuffer, at: CMTime)?
    @ObservationIgnored private var stale = false
    /// Кадров в пути на видеокарте: третий уже отстал бы от звука
    @ObservationIgnored private var flying = 0
    @ObservationIgnored private var run = 0
    @ObservationIgnored private var hdr = false
    @ObservationIgnored private var source = CGSize.zero
    @ObservationIgnored private var frameMs = 1000.0 / 24
    @ObservationIgnored private var gaps: [Double] = []
    /// Сколько проходит от кадра плеера до готовой картинки: на столько вперёд и просим
    @ObservationIgnored private var delay = 0.02
    @ObservationIgnored private var drawnAt = 0.0
    @ObservationIgnored private var ended = 0.0
    @ObservationIgnored private var pace = Upscale.Pace()
    /// Не потянуло и самую лёгкую: до конца просмотра
    @ObservationIgnored private var gaveUp = false
    /// Предел этого просмотра: устройство нагрелось или бережёт заряд, запоминать такое незачем
    @ObservationIgnored private var passing = UpscaleNet.max
    @ObservationIgnored private var limits = Upscale.Limits(UserDefaults.standard.dictionary(forKey: "upscaleLimits") as? [String: String] ?? [:])
    @ObservationIgnored private var watching: [Task<Void, Never>] = []
    /// Мс средней сети на кадре этого размера: завтра видеокарта может быть свободнее, поэтому до перезапуска
    private static var known: [String: Double] = [:]

    init(_ model: PlayerModel) {
        self.model = model
        view.owner = self
        for name in [ProcessInfo.thermalStateDidChangeNotification, .NSProcessInfoPowerStateDidChange] {
            watching.append(Task { [weak self] in for await _ in NotificationCenter.default.notifications(named: name).map({ _ in () }) { self?.refresh() } })
        }
    }

    // MARK: Выбор

    var chosen: UpscaleSettings { model?.app?.settings?.upscale ?? UpscaleSettings() }
    /// У остального такой строки в настройках нет
    #if os(visionOS)
    /// Улучшенный кадр — слой поверх видео. Чёток ли он на экране зала и успевает ли за 90 кадрами шлема, видно только на самом шлеме:
    /// пока не проверено — выключено
    var fits: Bool { false }
    #else
    var fits: Bool { model?.session.map { Upscale.suits(anime: $0.title.anime, genres: $0.title.genres) } == true && UpscaleGPU.device != nil }
    #endif

    func choose(_ mode: UpscaleMode) { pick(["mode": .string(mode.rawValue)]) }
    func choose(clean: Bool) { pick(["clean": .bool(clean)]) }
    private func pick(_ change: [String: JSONBody.Value]) {
        // Выбрали здесь рукой — даём сети ещё одну попытку
        limits = Upscale.Limits()
        UserDefaults.standard.removeObject(forKey: "upscaleLimits")
        (gaveUp, passing) = (false, .max)
        Task { [weak model] in await model?.app?.updateSettings(JSONBody(["upscale": .object(change)])) }
    }

    var stats: String? {
        guard chosen.mode != .off, fits else { return nil }
        guard let now else { return why?.why }
        let size = { (s: CGSize) in "\(Int(s.width))×\(Int(s.height))" }
        let ms = String(format: "%.1f", now.ms).replacing(".", with: Format.comma)
        return [now.net.model, now.clean ? L("без шума") : nil, "\(size(now.from)) → \(size(now.to))", L("\(ms)\u{00A0}мс")].compactMap(\.self).joined(separator: " · ")
    }

    // MARK: Что включить

    /// Другая серия, качество или версия: прежние кадры не в счёт.
    func fresh() {
        detach()
        (hdr, source, last, now) = (false, .zero, nil, nil)
        view.hide()
    }

    /// Сверяет желаемое с тем, что есть. Зовут при любой перемене: выбор, размер экрана, начало серии, заряд.
    func refresh() {
        guard let model, let item = model.player.currentItem, model.phase == .ready, fits else { return stop() }
        if source == .zero { source = item.presentationSize }
        let version = model.session?.version, set = chosen
        // Сервер мог перевести HDR в обычный цвет; у скачанного судим по самому кадру
        let bright = hdr || version?.hdr != nil && model.session?.isLocal != true && model.session?.decision?.video != "transcode"
        let box = view.box(source, filled: model.filled)
        let new: Upscale.Block? = bright ? .hdr : gaveUp || ProcessInfo.processInfo.thermalState == .critical ? .slow
            : box.width > 0 && source.width > 0 && Double(box.width / source.width) < Upscale.worth ? .small : nil
        if why != new { why = new }
        guard set.mode != .off, new == nil, box.width > 0, source.width > 0, !model.externalPlayback, !model.pictureInPicture else { return stop() }
        attach(item)
        view.fit(source, filled: model.filled)
        view.run(true)
        // Размер экрана сменился, а кадр стоит
        stale = true
        let net = net(set.mode)
        // Просили сильнее, чем устройство тянет: говорим об этом один раз
        if let net, let asked = set.mode.net, net < min(asked, passing), limits.lower(Int(source.width), Int(source.height), to: net) {
            UserDefaults.standard.set(limits.saved, forKey: "upscaleLimits")
            model.tell(L("Устройство не\u{00A0}успевает — включили «\(net.name)»"))
        }
        let file = (net ?? .fine).file(clean: set.clean)
        if gpu?.file != file { build(net ?? .fine, file) }
    }
    /// nil — ещё не измерили, что это устройство тянет. Неподъёмную сеть не включаем даже по просьбе: секунды рывков хуже обычной картинки
    private func net(_ mode: UpscaleMode) -> UpscaleNet? {
        let top = min(limits.net(Int(source.width), Int(source.height)), passing)
        guard let ms = Self.known[sizeKey] else { return nil }
        return Upscale.fit(fineMs: ms, frameMs: frameMs / Double(max(model?.rate ?? 1, 0.1)), ceiling: min(top, mode.net ?? Self.modest))
    }
    private var sizeKey: String { "\(Int(source.width))×\(Int(source.height))" }

    /// Выше чего «Авто» не поднимается: телефон, батарея, экономия заряда, нагрев
    private static var modest: UpscaleNet {
        let p = ProcessInfo.processInfo
        if p.isLowPowerModeEnabled || p.thermalState == .serious { return .light }
        #if os(iOS)
        if UIDevice.current.userInterfaceIdiom == .phone { return .fine }
        UIDevice.current.isBatteryMonitoringEnabled = true
        return UIDevice.current.batteryState == .unplugged ? .fine : .max
        #elseif os(macOS)
        let from = IOPSCopyPowerSourcesInfo().map { IOPSGetProvidingPowerSourceType($0.takeRetainedValue())?.takeUnretainedValue() as String? }
        return from == kIOPSBatteryPowerValue ? .fine : .max
        #else
        return .max
        #endif
    }

    func stop() {
        guard output != nil || gpu != nil || building != nil else { return view.run(false) }
        detach()
        building?.task.cancel()
        (gpu, building, last, measuring) = (nil, nil, nil, false)
        if now != nil { now = nil }
        view.run(false)
        view.hide()
    }
    func close() {
        stop()
        for t in watching { t.cancel() }
    }

    private func attach(_ i: AVPlayerItem) {
        guard item !== i || output == nil else { return }
        detach()
        // Как в самом видео, без пересчёта: цвет переводит шейдер
        let formats = [kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
                       kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange, kCVPixelFormatType_420YpCbCr10BiPlanarFullRange]
        let o = AVPlayerItemVideoOutput(pixelBufferAttributes: [kCVPixelBufferPixelFormatTypeKey as String: formats, kCVPixelBufferMetalCompatibilityKey as String: true,
                                                                kCVPixelBufferIOSurfacePropertiesKey as String: [String: Int]()])
        i.add(o)
        (output, item) = (o, i)
        (gaps, pace, last) = ([], Upscale.Pace(), nil)
        run += 1
        flying = 0
    }
    private func detach() {
        if let output { item?.remove(output) }
        (output, item) = (nil, nil)
        run += 1
        flying = 0
    }

    /// Прежняя сеть рисует, пока собирается новая.
    private func build(_ net: UpscaleNet, _ file: String) {
        guard building?.file != file else { return }
        building?.task.cancel()
        building = (file, Task { [weak self] in
            let made = await Self.make(file)
            guard let self, !Task.isCancelled, building?.file == file else { return }
            building = nil
            guard let made else { gaveUp = true; return refresh() }
            gpu = (file, net, made)
            pace = Upscale.Pace()
            (stale, delay) = (true, 0.02)
        })
    }
    private nonisolated static func make(_ file: String) async -> UpscaleGPU? {
        guard let url = Bundle(for: Upscaler.self).url(forResource: file, withExtension: "nn", subdirectory: "upscale") else { return nil }
        return try? UpscaleGPU(UpscaleFile(Data(contentsOf: url)))
    }

    // MARK: Кадр

    /// Экран готов к следующему кадру, `at` — когда его покажут.
    fileprivate func tick(_ at: Double) {
        guard let output, let item, let gpu, !measuring, flying < 2 else { return }
        let time = output.itemTime(forHostTime: at + delay)
        var shown = CMTime.invalid
        if output.hasNewPixelBuffer(forItemTime: time), let p = output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: &shown) {
            let gap = last.map { (shown - $0.at).seconds * 1000 }
            last = (p, shown)
            guard check(p) else { return }
            let missed = gap.map(count) ?? false
            if Self.known[sizeKey] == nil { return measure(gpu.work, p) }
            draw(gpu, p, shown, item, missed)
        } else if stale, let last {
            draw(gpu, last.pixels, last.at, item, false)
        } else if view.shown, item.timebase.map({ CMTimebaseGetRate($0) }) ?? 0 > 0, CACurrentMediaTime() - drawnAt > 1.5 {
            // Видео идёт, а кадры к нам не приходят: пусть его показывает обычный слой
            view.hide()
        }
    }

    /// Размер и цвет узнаём по самому кадру: сервер мог их поменять.
    private func check(_ p: CVPixelBuffer) -> Bool {
        let size = CGSize(width: CVPixelBufferGetWidth(p), height: CVPixelBufferGetHeight(p)), transfer = CVBufferCopyAttachment(p, kCVImageBufferTransferFunctionKey, nil) as? String
        let bright = [kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ, kCVImageBufferTransferFunction_ITU_R_2100_HLG].contains { $0 as String == transfer }
        guard size != source || bright != hdr else { return true }
        (source, hdr) = (size, bright)
        refresh()
        return output != nil
    }

    /// Длительность кадра — по самым коротким промежуткам: длинные и есть пропуски. true — между кадрами кого-то потеряли
    private func count(_ gap: Double) -> Bool {
        // Перемотка
        guard gap > 1, gap < 1000 else { gaps = []; pace = Upscale.Pace(); return false }
        gaps = gaps.suffix(23) + [gap]
        if gaps.count >= 6, let least = gaps.min(), abs(least - frameMs) > frameMs * 0.1 {
            frameMs = least
            Task { refresh() }
        }
        return gap > frameMs * 1.6
    }

    private func commands() -> (any MTLCommandBuffer)? {
        if queue == nil { queue = UpscaleGPU.device?.makeCommandQueue() }
        return queue?.makeCommandBuffer()
    }

    private func draw(_ g: (file: String, net: UpscaleNet, work: UpscaleGPU), _ p: CVPixelBuffer, _ shown: CMTime, _ item: AVPlayerItem, _ missed: Bool) {
        guard let commands = commands(), let surface = view.next(Self.space(p)) else { return }
        do { try g.work.run(p, commands); try g.work.draw(commands, to: surface.texture) } catch { return }
        let moving = item.timebase.map { CMTimebaseGetRate($0) > 0 } ?? false, now = CACurrentMediaTime()
        let due = moving ? moment(shown, item, now) : now
        if due > now { commands.present(surface, atTime: due) } else { commands.present(surface) }
        #if DEBUG && !targetEnvironment(simulator)
        if UserDefaults.standard.bool(forKey: "upscaleLog"), moving, let base = item.timebase {
            let want = CMSyncConvertTime(shown, from: base, to: CMClockGetHostTimeClock()).seconds
            nonisolated(unsafe) let commands = commands
            surface.addPresentedHandler { d in
                if d.presentedTime > 0 { NSLog("upscale %@ gpu %.1f ms, late %.1f ms%@", g.file, (commands.gpuEndTime - commands.gpuStartTime) * 1000, (d.presentedTime - want) * 1000, missed ? ", missed" : "") }
            }
        }
        #endif
        let mine = run, clean = g.file.hasSuffix("-clean"), to = CGSize(width: surface.texture.width, height: surface.texture.height)
        flying += 1
        stale = false
        commands.addCompletedHandler { [weak self] c in
            let (start, end, ok) = (c.gpuStartTime, c.gpuEndTime, c.status == .completed)
            Task { @MainActor in
                guard let self, mine == self.run else { return }
                self.flying -= 1
                // В фоне видеокарта приложению не служит: это не повод винить устройство
                guard ok else { return }
                // Кадры в пути накладываются: считаем только своё время
                let ms = (end - max(start, self.ended)) * 1000
                self.ended = end
                self.done(Now(net: g.net, clean: clean, from: self.source, to: to, ms: ms), took: end - now, due: due, moving: moving, missed: missed)
            }
        }
        commands.commit()
    }

    /// Цветовое пространство кадра. Обычный слой берёт готовое, а с неизвестными метками показывает как есть — и мы тоже.
    private static func space(_ p: CVPixelBuffer) -> CGColorSpace? {
        let labels = CVBufferCopyAttachments(p, .shouldPropagate) as? [String: Any] ?? [:]
        if let ready = labels[kCVImageBufferCGColorSpaceKey as String] { return (ready as! CGColorSpace) }
        guard labels[kCVImageBufferColorPrimariesKey as String] != nil else { return nil }
        return CVImageBufferCreateColorSpaceFromAttachments(labels as CFDictionary)?.takeRetainedValue()
    }

    /// Когда этот кадр должен быть на экране по часам плеера.
    private func moment(_ shown: CMTime, _ item: AVPlayerItem, _ now: Double) -> Double {
        guard let base = item.timebase else { return now }
        let t = CMSyncConvertTime(shown, from: base, to: CMClockGetHostTimeClock()).seconds
        return t.isFinite && t > now && t < now + 0.5 ? t : now
    }

    private func done(_ n: Now, took: Double, due: Double, moving: Bool, missed: Bool) {
        drawnAt = CACurrentMediaTime()
        delay += (min(0.1, took + 0.004) - delay) * 0.2
        var n = n
        if let was = now, was.net == n.net, was.from == n.from { n.ms = was.ms * 0.9 + n.ms * 0.1 }
        now = n
        view.show(at: due)
        // На паузе и с первым кадром спешить некуда
        guard moving, gpu?.net == n.net else { return }
        if pace.tooSlow(ms: n.ms, frameMs: frameMs / Double(max(model?.rate ?? 1, 0.1)), missed: missed, at: drawnAt) { heavy(n.net) }
    }

    /// Не успеваем: сеть легче, а если легче некуда — выключаем до конца просмотра.
    private func heavy(_ net: UpscaleNet) {
        let next = net.lighter, p = ProcessInfo.processInfo
        pace = Upscale.Pace()
        if let next { passing = next } else { gaveUp = true }
        // Горячее или бережёт заряд — это пройдёт, запоминать незачем
        var told = true
        if !p.isLowPowerModeEnabled, [.nominal, .fair].contains(p.thermalState) {
            told = limits.lower(Int(source.width), Int(source.height), to: next)
            UserDefaults.standard.set(limits.saved, forKey: "upscaleLimits")
        }
        if told { model?.tell(next.map { L("Устройство не\u{00A0}успевает — включили «\($0.name)»") } ?? Upscale.Block.slow.why) }
        refresh()
    }

    /// Кадр такого размера впервые: несколько раз считаем его средней сетью, пока виден обычный слой.
    private func measure(_ work: UpscaleGPU, _ p: CVPixelBuffer) {
        measuring = true
        let key = sizeKey, mine = run
        let pixels = Kept(pixels: p)
        Task { [weak self] in
            var all: [Double] = []
            // Видеокарта разгоняется не сразу, поэтому верим лучшему проходу; медленную долго не мучаем
            while all.count < 12, all.reduce(0, +) < 250 {
                guard let c = self?.commands(), (try? work.run(pixels.pixels, c)) != nil else { break }
                let ms: Double? = await withCheckedContinuation { go in
                    c.addCompletedHandler { b in go.resume(returning: b.status == .completed ? (b.gpuEndTime - b.gpuStartTime) * 1000 : nil) }
                    c.commit()
                }
                guard let ms else { break }
                all.append(ms)
            }
            guard let self else { return }
            measuring = false
            guard mine == run else { return }
            // Не посчитала вовсе — пробуем со средней, дальше решит скорость
            Self.known[key] = all.min() ?? frameMs / 2
            #if DEBUG
            if UserDefaults.standard.bool(forKey: "upscaleLog") { NSLog("upscale auto %@: %.1f ms", key, all.min() ?? 0) }
            #endif
            stale = true
            refresh()
        }
    }
    private struct Kept: @unchecked Sendable { let pixels: CVPixelBuffer }
}

/// Поверхность поверх видео: сама не ловит касаний и молчит, пока рисовать нечего.
final class UpscaleView: PlatformView {
    fileprivate weak var owner: Upscaler?
    private let picture = CAMetalLayer()
    private var link: CADisplayLink?
    private var running = false
    private(set) var shown = false
    private var showing: Task<Void, Never>?

    init() {
        super.init(frame: .zero)
        picture.device = UpscaleGPU.device
        picture.pixelFormat = .bgr10a2Unorm
        picture.framebufferOnly = true
        picture.isOpaque = true
        picture.isHidden = true
        #if os(macOS)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.addSublayer(picture)
        #else
        isUserInteractionEnabled = false
        clipsToBounds = true
        layer.addSublayer(picture)
        #endif
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    #if os(macOS)
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func viewDidMoveToWindow() { super.viewDidMoveToWindow(); moved() }
    override func layout() { super.layout(); changed() }
    override func viewDidChangeBackingProperties() { super.viewDidChangeBackingProperties(); changed() }
    private var density: CGFloat { window?.backingScaleFactor ?? 0 }
    private func makeLink() -> CADisplayLink { displayLink(target: self, selector: #selector(tick)) }
    #else
    override func didMoveToWindow() { super.didMoveToWindow(); moved() }
    override func layoutSubviews() { super.layoutSubviews(); changed() }
    #if os(visionOS)
    private var density: CGFloat { traitCollection.displayScale }
    #else
    private var density: CGFloat { window?.screen.scale ?? 0 }
    #endif
    private func makeLink() -> CADisplayLink { CADisplayLink(target: self, selector: #selector(tick)) }
    #endif

    private func moved() {
        link?.invalidate()
        link = nil
        if window != nil {
            let l = makeLink()
            l.isPaused = !running
            l.add(to: .main, forMode: .common)
            link = l
        }
        changed()
    }
    /// Разметка идёт посреди перерисовки экрана: менять наблюдаемое там нельзя
    private func changed() { Task { owner?.refresh() } }
    @objc private func tick(_ l: CADisplayLink) { owner?.tick(l.targetTimestamp) }

    /// Сколько точек экрана занимает картинка.
    fileprivate func box(_ source: CGSize, filled: Bool) -> CGSize {
        guard source.height > 0, bounds.height > 0 else { return .zero }
        let b = Picture.box(in: bounds.size, aspect: aspect(source), filled: filled)
        return CGSize(width: b.width * density, height: b.height * density)
    }
    /// Стороны показа: точки видео бывают не квадратными
    private func aspect(_ source: CGSize) -> Double { owner?.shape ?? source.width / source.height }

    fileprivate func fit(_ source: CGSize, filled: Bool) {
        let b = Picture.box(in: bounds.size, aspect: aspect(source), filled: filled)
        guard density > 0, b.width > 0 else { return }
        // По целым точкам экрана: иначе система размоет готовое ещё раз
        let snap = { (v: CGFloat) in (v * self.density).rounded() / self.density }
        let frame = CGRect(x: snap(b.minX), y: snap(b.minY), width: snap(b.width), height: snap(b.height))
        let size = CGSize(width: min((frame.width * density).rounded(), source.width * 2), height: min((frame.height * density).rounded(), source.height * 2))
        guard picture.frame != frame || picture.drawableSize != size || picture.contentsScale != density else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contentsScale = density
        picture.frame = frame
        picture.drawableSize = size
        CATransaction.commit()
    }
    fileprivate func run(_ on: Bool) {
        guard running != on else { return }
        running = on
        link?.isPaused = !on
    }
    fileprivate func next(_ space: CGColorSpace?) -> (any CAMetalDrawable)? {
        if picture.colorspace != space { picture.colorspace = space }
        return picture.nextDrawable()
    }
    /// Кадр ещё в пути к экрану: открываем слой, когда он там появится.
    fileprivate func show(at due: Double) {
        guard !shown, showing == nil else { return }
        showing = Task {
            try? await Task.sleep(for: .seconds(max(0, due - CACurrentMediaTime()) + 0.03))
            guard !Task.isCancelled else { return }
            (showing, shown) = (nil, true)
            visible(true)
        }
    }
    fileprivate func hide() {
        showing?.cancel()
        (showing, shown) = (nil, false)
        visible(false)
    }
    private func visible(_ on: Bool) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.isHidden = !on
        CATransaction.commit()
    }
}

private extension Upscaler {
    var shape: Double? { model.map { Double($0.pictureAspect) } }
}
