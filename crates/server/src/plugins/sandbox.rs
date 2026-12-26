//! Песочница: модуль WebAssembly с пределами памяти и времени. Наружу у него один выход — [`Host`].
//!
//! Всё здесь занимает поток надолго, поэтому вызывается только через `spawn_blocking`.

use std::{
    any::Any,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Condvar, Mutex, Weak},
    time::{Duration, Instant},
};

use dalycinema_plugin::{
    About, Error, Result,
    wire::{self, ABI, Ask, Call},
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use wasmtime::{
    Caller, Config, Engine, Extern, InstanceAllocationStrategy, InstancePre, Linker, Memory, Module, PoolingAllocationConfig,
    ResourceLimiter, Store, Trap, TypedFunc, UpdateDeadline,
};

const MEMORY: usize = 64 << 20;
const TABLE: usize = 100_000;
/// Одно обращение вместе с телом запроса
const MESSAGE: usize = 20 << 20;
/// JSON в памяти сервера занимает в разы больше, чем текстом: большое ходит байтами
const JSON: usize = 4 << 20;
/// Обращений к серверу за вызов; у сети и журнала пределы свои
const ASKS: u32 = 10_000;
/// Как часто сторож сверяет часы с тем, что сейчас работает
const TICK: Duration = Duration::from_millis(50);

/// Что сервер делает по просьбе плагина.
pub trait Host: Any + Send {
    fn ask(&mut self, ask: Ask, tail: &[u8]) -> Result<(Value, Vec<u8>)>;
}
/// Описанию плагина помощь сервера не нужна.
pub struct Nobody;
impl Host for Nobody {
    fn ask(&mut self, ask: Ask, _: &[u8]) -> Result<(Value, Vec<u8>)> {
        match ask {
            Ask::Log { .. } => Ok((Value::Null, vec![])),
            _ => Err(Error::new("описание плагина не может обращаться к серверу")),
        }
    }
}

struct State {
    host: Box<dyn Host>,
    time: Duration,
    deadline: Instant,
    /// Ответ больше никому не нужен
    stop: CancellationToken,
    asks: u32,
    /// Сколько памяти плагин просил, если больше, чем можно
    hungry: Option<usize>,
}
impl ResourceLimiter for State {
    fn memory_growing(&mut self, _: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        if desired > MEMORY {
            self.hungry = Some(desired);
        }
        Ok(desired <= MEMORY)
    }
    fn table_growing(&mut self, _: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= TABLE)
    }
    fn instances(&self) -> usize {
        1
    }
    fn tables(&self) -> usize {
        1
    }
    fn memories(&self) -> usize {
        1
    }
}

/// Проверенный модуль, готовый к запуску: осталось дать ему чистую память.
#[derive(Clone)]
pub struct Ready(InstancePre<State>);
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ready")
    }
}

pub struct Sandbox {
    engine: Engine,
    linker: Linker<State>,
    clock: Arc<Clock>,
}

/// Ответ плагина: значение и хвост из байтов
type Answer = Result<(Value, Vec<u8>)>;

impl Sandbox {
    /// `seats` — сколько вызовов бывает сразу: под них память размечается заранее.
    pub fn new(seats: u32) -> anyhow::Result<Self> {
        let start = |pool: bool| {
            let mut c = Config::new();
            c.epoch_interruption(true).max_wasm_stack(512 << 10);
            if pool {
                // Место из пула wasmtime сам возвращает к исходному виду: память одного вызова в другой не попадёт
                let mut p = PoolingAllocationConfig::new();
                p.total_core_instances(seats).total_memories(seats).total_tables(seats).table_elements(TABLE);
                c.allocation_strategy(InstanceAllocationStrategy::Pooling(p));
            }
            Engine::new(&c)
        };
        // Пул занимает много адресов, хотя и не памяти: где их не дают, память размечается на каждый вызов
        let engine = start(true).or_else(|e| {
            tracing::warn!(error = format!("{e:#}"), "no address space for a plugin pool");
            start(false)
        });
        let engine = engine.map_err(|e| anyhow::anyhow!("cannot start WebAssembly: {e:#}"))?;
        let mut linker = Linker::new(&engine);
        linker.func_wrap("dalycinema", "host", host_call).map_err(|e| anyhow::anyhow!("cannot link the host: {e:#}"))?;
        let clock = Arc::new(Clock::default());
        Clock::start(&clock, &engine)?;
        Ok(Self { engine, linker, clock })
    }

    /// Чем собран машинный код: с другой версией движка или настройками он не годится.
    pub fn fingerprint(&self) -> String {
        let mut h = DefaultHasher::new();
        self.engine.precompile_compatibility_hash().hash(&mut h);
        format!("{:016x}", h.finish())
    }

    /// Компилирует и проверяет, что это плагин и что серверу есть чем ему ответить.
    pub fn compile(&self, wasm: &[u8]) -> Result<Ready> {
        // Текстовую запись wasmtime здесь не читает: годится только двоичный модуль
        let module = Module::new(&self.engine, wasm).map_err(|e| {
            tracing::info!(error = format!("{e:#}"), "cannot compile a plugin");
            Error::new("это не модуль WebAssembly, или он испорчен")
        })?;
        if let Some(i) = module.imports().find(|i| (i.module(), i.name()) != ("dalycinema", "host")) {
            return Err(Error::new(format!("плагину нужно то, чего сервер не даёт: {}.{}", i.module(), i.name())));
        }
        if module.get_export("dc_abi").is_none() {
            return Err(Error::new("это модуль WebAssembly, но не плагин DalyCinema"));
        }
        self.ready(&module)
    }
    fn ready(&self, module: &Module) -> Result<Ready> {
        self.linker.instantiate_pre(module).map(Ready).map_err(|e| Error::new(format!("плагин собран не по договору: {}", e.root_cause())))
    }
    pub fn save(&self, ready: &Ready) -> anyhow::Result<Vec<u8>> {
        ready.0.module().serialize().map_err(|e| anyhow::anyhow!("cannot save a module: {e:#}"))
    }
    /// # Safety
    /// `code` — нетронутый ответ [`Self::save`]: это машинный код, и движок поверит ему на слово.
    #[allow(unsafe_code)]
    pub unsafe fn load(&self, code: &[u8]) -> anyhow::Result<Ready> {
        // SAFETY: за содержимое ручается вызывающий, а чужую версию движок отвергает сам
        let module = unsafe { Module::deserialize(&self.engine, code) }.map_err(|e| anyhow::anyhow!("{e:#}"))?;
        self.ready(&module).map_err(|e| anyhow::anyhow!(e.text))
    }

    /// Описание и версия договора, по которой плагин собран.
    pub fn describe(&self, plugin: &Ready) -> Result<(About, u32)> {
        let mut abi = 0;
        let (done, _) = self.run(plugin, Box::new(Nobody), Duration::from_secs(5), CancellationToken::new(), |i, s| {
            abi = i.get_typed_func::<(), u32>(&mut *s, "dc_abi")?.call(&mut *s, ())?;
            i.get_typed_func::<(), u64>(&mut *s, "dc_describe")?.call(s, ())
        });
        let about = serde_json::from_value(done?.0).map_err(|_| Error::new("описание плагина не по договору"))?;
        Ok((about, abi))
    }

    /// Возвращает и `host`: в нём остался журнал. `stop` прерывает вызов, ответ которого уже не нужен.
    pub fn call<H: Host>(&self, plugin: &Ready, call: &Call, host: H, time: Duration, stop: CancellationToken) -> (Answer, Option<Box<H>>) {
        let input = wire::pack(call, &[]);
        let (done, host) = self.run(plugin, Box::new(host), time, stop, |i, s| {
            let at = i.get_typed_func::<u32, u32>(&mut *s, "dc_alloc")?.call(&mut *s, input.len() as u32)?;
            i.get_memory(&mut *s, "memory").ok_or_else(no_memory)?.write(&mut *s, at as usize, &input)?;
            i.get_typed_func::<(u32, u32), u64>(&mut *s, "dc_call")?.call(s, (at, input.len() as u32))
        });
        (done, (host as Box<dyn Any>).downcast().ok())
    }

    fn run(
        &self,
        plugin: &Ready,
        host: Box<dyn Host>,
        time: Duration,
        stop: CancellationToken,
        f: impl FnOnce(&wasmtime::Instance, &mut Store<State>) -> wasmtime::Result<u64>,
    ) -> (Answer, Box<dyn Host>) {
        let _running = self.clock.run();
        let deadline = Instant::now() + time;
        let mut store = Store::new(&self.engine, State { host, time, deadline, stop, asks: 0, hungry: None });
        store.limiter(|s| s);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(|s| {
            let s = s.data();
            Ok(if Instant::now() >= s.deadline || s.stop.is_cancelled() { UpdateDeadline::Interrupt } else { UpdateDeadline::Continue(1) })
        });
        let result = (|| {
            let instance = plugin.0.instantiate(&mut store)?;
            let abi: TypedFunc<(), u32> = instance.get_typed_func(&mut store, "dc_abi")?;
            let abi = abi.call(&mut store, ())?;
            if !(1..=ABI).contains(&abi) {
                let old = if abi < 1 { "обновите плагин" } else { "обновите сервер" };
                return Ok(Err(Error::new(format!("плагин собран для договора {abi}, а сервер понимает до {ABI}: {old}"))));
            }
            let out = f(&instance, &mut store)?;
            let memory = instance.get_memory(&mut store, "memory").ok_or_else(no_memory)?;
            Ok(reply(slice(memory.data(&store), (out >> 32) as u32, out as u32)?))
        })();
        let result = result.unwrap_or_else(|e| Err(broken(store.data(), &e)));
        (result, store.into_data().host)
    }
}

/// Один поток на всех: пока что-то работает, он двигает счёт эпох, и каждый вызов сверяет свой срок.
#[derive(Default)]
struct Clock {
    running: Mutex<usize>,
    wake: Condvar,
}
impl Clock {
    fn start(this: &Arc<Self>, engine: &Engine) -> anyhow::Result<()> {
        let (clock, engine) = (Arc::downgrade(this), engine.weak());
        let tick = move || {
            while let (Some(clock), Some(engine)) = (Weak::upgrade(&clock), engine.upgrade()) {
                let running = clock.running.lock().unwrap_or_else(|e| e.into_inner());
                // Срок нужен, чтобы поток заметил, что песочницы больше нет
                let idle = clock.wake.wait_timeout_while(running, Duration::from_secs(5), |n| *n == 0);
                let busy = idle.is_ok_and(|(n, _)| *n > 0);
                engine.increment_epoch();
                drop((clock, engine));
                if busy {
                    std::thread::sleep(TICK);
                }
            }
        };
        std::thread::Builder::new().name("plugin-clock".into()).spawn(tick)?;
        Ok(())
    }
    fn run(&self) -> Running<'_> {
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.wake.notify_one();
        Running(self)
    }
}
struct Running<'a>(&'a Clock);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    }
}

fn broken(s: &State, e: &wasmtime::Error) -> Error {
    let mb = |n: usize| n.div_ceil(1 << 20);
    Error::new(match e.downcast_ref::<Trap>() {
        _ if s.stop.is_cancelled() => "вызов отменён".into(),
        _ if Instant::now() >= s.deadline => format!("плагин не уложился в отведённое время: {} с", s.time.as_secs_f32()),
        _ if s.hungry.is_some() => {
            format!("плагину не хватило {} МБ памяти: он просил {}", mb(MEMORY), mb(s.hungry.unwrap_or_default()))
        }
        Some(Trap::UnreachableCodeReached) => "плагин остановился из-за своей ошибки: подробности в его журнале".into(),
        Some(trap) => format!("плагин сломался: {trap}"),
        None => format!("плагин сломался: {}", e.root_cause()),
    })
}

fn no_memory() -> wasmtime::Error {
    wasmtime::format_err!("у модуля нет памяти")
}
fn slice(memory: &[u8], at: u32, len: u32) -> wasmtime::Result<&[u8]> {
    let bytes = memory.get(at as usize..).and_then(|m| m.get(..len as usize));
    bytes.filter(|b| b.len() <= MESSAGE).ok_or_else(|| wasmtime::format_err!("неверный адрес или слишком длинное сообщение"))
}
fn short(raw: &[u8]) -> bool {
    raw.first_chunk::<4>().is_some_and(|n| u32::from_le_bytes(*n) as usize <= JSON)
}
fn unpack<T: DeserializeOwned>(raw: &[u8]) -> Option<(T, &[u8])> {
    short(raw).then(|| wire::unpack(raw))?
}
fn reply(raw: &[u8]) -> Result<(Value, Vec<u8>)> {
    if !short(raw) {
        return Err(Error::new("ответ плагина слишком большой или не по договору"));
    }
    wire::reply(raw).map(|(v, tail)| (v, tail.to_vec()))
}

fn host_call(mut caller: Caller<'_, State>, at: u32, len: u32) -> wasmtime::Result<u64> {
    let memory: Memory = caller.get_export("memory").and_then(Extern::into_memory).ok_or_else(no_memory)?;
    let raw = slice(memory.data(&caller), at, len)?.to_vec();
    let s = caller.data_mut();
    s.asks += 1;
    wasmtime::ensure!(s.asks <= ASKS, "слишком много обращений к серверу за один вызов: можно не больше {ASKS}");
    wasmtime::ensure!(Instant::now() < s.deadline && !s.stop.is_cancelled(), "время вышло");
    let answer = wire::answer(match unpack::<Ask>(&raw) {
        Some((ask, tail)) => s.host.ask(ask, tail),
        None => Err(Error::new("обращение не по договору")),
    });
    // Больше, чем поместится, просить бессмысленно: пусть скажет об этом понятно
    let alloc = caller.get_export("dc_alloc").and_then(Extern::into_func).ok_or_else(|| wasmtime::format_err!("нет dc_alloc"))?;
    let to = alloc.typed::<u32, u32>(&caller)?.call(&mut caller, answer.len() as u32)?;
    memory.write(&mut caller, to as usize, &answer)?;
    Ok(u64::from(to) << 32 | answer.len() as u64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Плагин на WAT: `body` — тело `dc_call`, `data` — ответ, лежащий по адресу 1024.
    fn module(sandbox: &Sandbox, abi: u32, data: &[u8], body: &str) -> Result<Ready> {
        let hex: String = data.iter().map(|b| format!("\\{b:02x}")).collect();
        sandbox.compile(
            &wat::parse_str(format!(
                r#"(module
                (import "dalycinema" "host" (func $host (param i32 i32) (result i64)))
                (memory (export "memory") 32)
                (global $next (mut i32) (i32.const 1048576))
                (data (i32.const 1024) "{hex}")
                (func (export "dc_abi") (result i32) (i32.const {abi}))
                (func $alloc (export "dc_alloc") (param $n i32) (result i32)
                    (global.get $next) (global.set $next (i32.add (global.get $next) (local.get $n))))
                (func $data (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {})))
                (func (export "dc_describe") (result i64) (call $data))
                (func (export "dc_call") (param $at i32) (param $len i32) (result i64) {body}))"#,
                data.len()
            ))
            .unwrap(),
        )
    }
    struct Echo(Vec<Ask>);
    impl Host for Echo {
        fn ask(&mut self, ask: Ask, tail: &[u8]) -> Result<(Value, Vec<u8>)> {
            self.0.push(ask);
            Ok((json!("от сервера"), tail.to_vec()))
        }
    }
    fn call(abi: u32, data: &[u8], body: &str, time: u64) -> (Result<(Value, Vec<u8>)>, Echo) {
        let s = Sandbox::new(2).unwrap();
        let m = module(&s, abi, data, body).unwrap();
        let (done, host) = s.call(&m, &Call::Login, Echo(vec![]), Duration::from_millis(time), CancellationToken::new());
        (done, *host.unwrap())
    }
    fn error(body: &str, time: u64) -> String {
        call(ABI, b"", body, time).0.unwrap_err().text
    }

    #[test]
    fn talks_through_memory() {
        let ok = wire::answer(Ok((json!({"a": 1}), b"torrent".into())));
        assert_eq!(call(ABI, &ok, "(call $data)", 1000).0.unwrap(), (json!({"a": 1}), b"torrent".to_vec()));
        // Плагин просит сервер и возвращает его ответ как свой
        let ask = wire::pack(&Ask::Now, b"xyz");
        let body = format!("(call $host (i32.const 1024) (i32.const {}))", ask.len());
        let (done, host) = call(ABI, &ask, &body, 1000);
        assert_eq!((done.unwrap(), host.0), ((json!("от сервера"), b"xyz".to_vec()), vec![Ask::Now]));
        let refusal = wire::answer(Err(Error::login()));
        assert_eq!(call(ABI, &refusal, "(call $data)", 1000).0.unwrap_err(), Error::login());
    }

    #[test]
    fn describes_itself() {
        let s = Sandbox::new(2).unwrap();
        let about = About::new("demo", "Демо", "1.0.0");
        let data = wire::answer(Ok((json!(about), vec![])));
        for abi in [1, ABI] {
            assert_eq!(s.describe(&module(&s, abi, &data, "(call $data)").unwrap()).unwrap(), (about.clone(), abi));
        }
        assert!(s.describe(&module(&s, ABI, b"", "(call $data)").unwrap()).is_err());
    }

    #[test]
    fn endless_and_hungry_are_stopped() {
        let started = Instant::now();
        assert_eq!(error("(loop $l (br $l)) (unreachable)", 300), "плагин не уложился в отведённое время: 0.3 с");
        assert!(started.elapsed() < Duration::from_secs(3));
        // Памяти просят, пока дают, а потом падают
        let grow = "(loop $l (br_if $l (i32.ne (memory.grow (i32.const 64)) (i32.const -1)))) (unreachable)";
        assert_eq!(error(grow, 5000), "плагину не хватило 64 МБ памяти: он просил 66");
        assert!(error("(unreachable)", 1000).contains("в его журнале"));
        assert!(error("(i64.extend_i32_u (i32.div_u (local.get $len) (i32.const 0)))", 1000).contains("divide by zero"));
        assert!(error("(return (call 5 (local.get $at) (local.get $len)))", 1000).contains("stack"));
        let ask = wire::pack(&Ask::Now, &[]);
        let spam = format!(
            "(loop $l (drop (call $host (i32.const 1024) (i32.const {}))) (global.set $next (i32.const 1048576)) (br $l)) (unreachable)",
            ask.len()
        );
        let (done, host) = call(ABI, &ask, &spam, 5000);
        assert!(done.unwrap_err().text.contains("слишком много обращений"));
        assert_eq!(host.0.len() as u32, ASKS);
    }

    #[test]
    fn nobody_waits_nobody_works() {
        let s = Arc::new(Sandbox::new(2).unwrap());
        let m = module(&s, ABI, b"", "(loop $l (br $l)) (unreachable)").unwrap();
        let stop = CancellationToken::new();
        let (sandbox, token, started) = (s.clone(), stop.clone(), Instant::now());
        let work = std::thread::spawn(move || sandbox.call(&m, &Call::Login, Echo(vec![]), Duration::from_secs(30), token).0);
        std::thread::sleep(Duration::from_millis(100));
        stop.cancel();
        assert_eq!(work.join().unwrap().unwrap_err().text, "вызов отменён");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    /// Место в пуле одно и то же, а следов прежнего вызова в нём нет: ни в памяти, ни в глобальных, ни в выросших страницах.
    #[test]
    fn memory_starts_clean() {
        let s = Sandbox::new(1).unwrap();
        let zero = wire::answer(Ok((json!("чисто"), vec![])));
        let body = "(if (i32.or (i32.load (i32.const 500000)) (i32.ne (memory.size) (i32.const 32))) (then (unreachable)))
            (if (i32.ne (global.get $next) (i32.add (i32.const 1048576) (local.get $len))) (then (unreachable)))
            (i32.store (i32.const 500000) (i32.const 7)) (i32.store8 (i32.const 1030) (i32.const 0)) (global.set $next (i32.const 9))
            (drop (memory.grow (i32.const 4))) (i32.store (i32.const 2200000) (i32.const 7))
            (i32.store8 (i32.const 1030) (i32.const {}))
            (call $data)";
        let m = module(&s, ABI, &zero, &body.replace("{}", &zero[6].to_string())).unwrap();
        for _ in 0..50 {
            let done = s.call(&m, &Call::Login, Echo(vec![]), Duration::from_secs(5), CancellationToken::new()).0;
            assert_eq!(done.unwrap().0, json!("чисто"));
        }
    }

    #[test]
    fn lies_do_not_reach_the_server() {
        for body in ["(i64.const -1)", "(i64.const 0xffffffff00000010)", "(i64.const 0x0000000001ffffff)"] {
            assert!(error(body, 1000).contains("неверный адрес"), "{body}");
        }
        assert!(error("(i64.const 0)", 1000).contains("не по договору"));
        assert!(error("(call $host (i32.const -4) (i32.const 100))", 1000).contains("неверный адрес"));
        // Длина JSON больше самого сообщения
        assert!(call(ABI, b"\xff\0\0\0{}", "(call $data)", 1000).0.is_err());
    }

    #[test]
    fn strangers_are_refused_with_a_reason() {
        let s = Sandbox::new(2).unwrap();
        let refused = |wat: &str| s.compile(&wat::parse_str(wat).unwrap()).unwrap_err().text;
        assert!(refused("(module)").contains("не плагин DalyCinema"));
        let wasi = r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)))"#;
        assert!(refused(wasi).contains("чего сервер не даёт: wasi_snapshot_preview1.fd_write"));
        assert!(s.compile(b"\0asm????").unwrap_err().text.contains("не модуль"));
        assert!(s.compile(b"(module)").unwrap_err().text.contains("не модуль"));
        let old = call(0, b"", "(i64.const 0)", 1000).0.unwrap_err().text;
        assert!(old.contains("договора 0") && old.contains("обновите плагин"), "{old}");
        assert!(call(9, b"", "(i64.const 0)", 1000).0.unwrap_err().text.contains("обновите сервер"));
        // Сразу просит гигабайт
        let huge =
            wat::parse_str(r#"(module (memory (export "memory") 16384) (func (export "dc_abi") (result i32) (i32.const 1)))"#).unwrap();
        let error = s.describe(&s.compile(&huge).unwrap()).unwrap_err().text;
        assert!(error.contains("памяти: он просил 1024"), "{error}");
    }
}
