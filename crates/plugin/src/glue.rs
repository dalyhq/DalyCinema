//! Стык с сервером. Вызывает его только [`export_plugin!`](crate::export_plugin).

use serde_json::{Value, json};

use crate::{
    Link, Plugin, Result, SubFile,
    wire::{self, Call},
};

pub fn describe<P: Plugin>() -> Vec<u8> {
    wire::answer(serde_json::to_value(P::about()).map_err(Into::into).map(|v| (v, vec![])))
}

pub fn call<P: Plugin>(input: &[u8]) -> Vec<u8> {
    let done = match wire::unpack::<Call>(input) {
        Some((call, _)) => run::<P>(call),
        None => crate::fail("вызов не по договору"),
    };
    wire::answer(done)
}
fn run<P: Plugin>(call: Call) -> Result<(Value, Vec<u8>)> {
    let plain = |v: Value| Ok((v, vec![]));
    match call {
        Call::Search(q) => plain(json!(P::search(q)?)),
        Call::Latest(page) => plain(json!(P::latest(page)?)),
        Call::Resolve(r) => match P::resolve(r)? {
            Link::Magnet(m) => plain(json!({"magnet": m})),
            Link::Url(u) => plain(json!({"url": u})),
            Link::Torrent(bytes) => Ok((json!({}), bytes)),
        },
        Call::Inspect(r) => plain(json!(P::inspect(r)?)),
        Call::Login => plain(json!(P::login()?)),
        Call::FindSubtitles(q) => plain(json!(P::find_subtitles(q)?)),
        Call::GetSubtitles(id) => {
            let SubFile { name, bytes } = P::get_subtitles(id)?;
            Ok((json!({"name": name}), bytes))
        }
        Call::Shelves => plain(json!(P::shelves()?)),
        Call::Event(e) => plain(json!(P::event(e)?)),
        Call::CheckSettings => plain(json!(P::check_settings()?)),
        Call::Find(q) => plain(json!(P::find(q)?)),
        Call::Details { id, lang } => plain(json!(P::details(id, lang)?)),
        Call::Images { id, kind } => plain(json!(P::images(id, kind)?)),
        Call::Ratings(ids) => plain(json!(P::ratings(ids)?)),
        Call::Person { id, lang } => plain(json!(P::person(id, lang)?)),
        Call::Recommend(ids) => plain(json!(P::recommend(ids)?)),
        Call::Actions(t) => plain(json!(P::actions(t)?)),
        Call::Run(c) => plain(json!(P::run(c)?)),
        Call::Tick(key) => plain(json!(P::tick(key)?)),
        Call::Markers(e) => plain(json!(P::markers(e)?)),
        Call::Page(r) => plain(json!(P::page(r)?)),
        Call::MyShelves => plain(json!(P::my_shelves()?)),
        Call::Watched(w) => plain(json!(P::watched(w)?)),
        Call::Section(t) => plain(json!(P::section(t)?)),
    }
}

/// Отдаёт буфер другой стороне: адрес в старших 32 битах, длина в младших.
#[cfg(target_arch = "wasm32")]
pub fn give(out: Vec<u8>) -> u64 {
    let out = Box::leak(out.into_boxed_slice());
    (out.as_ptr() as u64) << 32 | out.len() as u64
}
/// Буфер, который заполнит сервер.
#[cfg(target_arch = "wasm32")]
pub fn alloc(len: u32) -> u32 {
    Box::leak(vec![0u8; len as usize].into_boxed_slice()).as_mut_ptr() as u32
}
/// Забирает буфер из [`alloc`], который сервер уже заполнил.
#[cfg(target_arch = "wasm32")]
pub fn take(at: u32, len: u32) -> Vec<u8> {
    // SAFETY: сервер пишет только в буферы, взятые у `alloc`, и возвращает их с той же длиной
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at as *mut u8, len as usize)) }.into_vec()
}
/// Паника станет строкой журнала: иначе от неё осталось бы только «unreachable».
#[cfg(target_arch = "wasm32")]
pub fn report_panics() {
    std::panic::set_hook(Box::new(|p| crate::log(crate::Level::Error, p)));
}

/// Делает из типа плагин: `export_plugin!(Мой);`.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        // Под обычную цель экспорта нет, но компилятор не должен считать плагин лишним
        #[cfg(not(target_arch = "wasm32"))]
        const _: (fn() -> Vec<u8>, fn(&[u8]) -> Vec<u8>) = ($crate::glue::describe::<$plugin>, $crate::glue::call::<$plugin>);
        #[cfg(target_arch = "wasm32")]
        const _: () = {
            #[unsafe(no_mangle)]
            extern "C" fn dc_abi() -> u32 {
                $crate::ABI
            }
            #[unsafe(no_mangle)]
            extern "C" fn dc_alloc(len: u32) -> u32 {
                $crate::glue::alloc(len)
            }
            #[unsafe(no_mangle)]
            extern "C" fn dc_describe() -> u64 {
                $crate::glue::report_panics();
                $crate::glue::give($crate::glue::describe::<$plugin>())
            }
            #[unsafe(no_mangle)]
            extern "C" fn dc_call(at: u32, len: u32) -> u64 {
                $crate::glue::report_panics();
                $crate::glue::give($crate::glue::call::<$plugin>(&$crate::glue::take(at, len)))
            }
        };
    };
}
