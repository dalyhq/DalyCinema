// Своя замена пакету rvfc-polyfill (он под GPL-3.0, а раздаём мы сборку под другой лицензией): его просит jassub.
// Нынешние браузеры сообщают о кадрах сами. Для старых хватает перерисовки экрана: время кадра — время видео.
if (typeof HTMLVideoElement !== 'undefined' && !('requestVideoFrameCallback' in HTMLVideoElement.prototype)) {
  let shown = 0
  Object.assign(HTMLVideoElement.prototype, {
    requestVideoFrameCallback(this: HTMLVideoElement, tell: VideoFrameRequestCallback) {
      return requestAnimationFrame(now => tell(now, {
        presentationTime: now, expectedDisplayTime: now, mediaTime: this.currentTime, presentedFrames: ++shown, width: this.videoWidth, height: this.videoHeight,
      }))
    },
    cancelVideoFrameCallback: (id: number) => cancelAnimationFrame(id),
  })
}
export {}
