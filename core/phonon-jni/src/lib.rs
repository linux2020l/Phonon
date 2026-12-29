//! JNI glue: the `external fun`s of Kotlin's `org.phonon.app.Core` (Core.kt), a thin layer
//! over phonon-api (DECISIONS I2): the API by name (phonon_api::json) of the one session
//! of this process (the app's station, its transmitters, its receivers), plus what only
//! the PC app's platform gives: Explorer dialogs, the loopback recording, the window caption.
//!
//! Every call crosses as plain types: a function name, its arguments as a JSON array,
//! byte arrays for binary arguments (a picture's WebP objects, a file), and a String or
//! a ByteArray back. An error is thrown as a java.lang.RuntimeException with the message;
//! a Rust panic is caught and thrown the same way (the app shows it, it does not crash).
//!
//! A transmitter and a receiver are handles (a Long). rxFeed / rxFlush deliver its events to the given
//! listener (`RxListener.onEvent(kind, json)`) on the calling thread, one at a time, with
//! no lock held, so the listener may call back (file_info, parts).

pub mod window;
pub mod dialogs;
pub mod loopback;
pub mod movie;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jbyteArray, jlong, jstring};
use jni::JNIEnv;
use serde_json::Value;

use phonon_api::json::{Args, Out, Res, Session};
use phonon_api::Receiver;

/// The app's session: one per process, as Kotlin's Core is one object.
pub fn session() -> &'static Session {
    static S: OnceLock<Session> = OnceLock::new();
    S.get_or_init(Session::new)
}

/// One call by name: the platform's own, else the API's.
pub fn call(name: &str, a: &Args, blobs: &[Vec<u8>]) -> Res {
    match name {
        // the PC's Explorer dialogs (dialogs.rs): the path, "" = cancelled
        "dialog_open" => dialogs::open(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_open_many" => dialogs::open_many(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_save" => dialogs::save(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_folder" => dialogs::folder(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "loopback_devices" => loopback::devices().map(Out::Str),
        "loopback_start" => loopback::start(&a.str(0)?).map(Out::Str),
        "loopback_read" => loopback::read().map(Out::Bytes),
        "loopback_current" => Ok(Out::Str(loopback::current())),
        "loopback_stop" => {
            loopback::stop();
            Ok("ok".into())
        }
        // a video file's frames (movie.rs)
        "movie_open" => movie::open(&a.str(0)?).map(Out::Str),
        "movie_frame" => movie::frame(a.f64(0)?, a.i64(1)?.max(0) as usize, a.i64(2)?.max(0) as usize).map(Out::Bytes),
        "movie_close" => {
            movie::close();
            Ok("ok".into())
        }
        "camera_open" => movie::camera_open(a.bool(0)).map(Out::Str),
        "camera_frame" => movie::camera_frame(a.i64(0)?.max(0) as usize, a.i64(1)?.max(0) as usize).map(Out::Bytes),
        "camera_close" => {
            movie::camera_close();
            Ok("ok".into())
        }
        "window_caption" => Ok(window::set_caption(a.bool(0), a.i64(1)? as u32, a.i64(2)? as u32).to_string().into()),
        _ => session().call(name, a, blobs),
    }
}

fn receiver(h: jlong) -> Result<Receiver, String> {
    session().receiver(h)
}

/// Run f; an Err or a panic becomes a pending Java exception (and the default return).
fn guard<T: Default>(env: &mut JNIEnv, f: impl FnOnce(&mut JNIEnv) -> Result<T, String>) -> T {
    let r = catch_unwind(AssertUnwindSafe(|| f(env)));
    let msg = match r {
        Ok(Ok(v)) => return v,
        Ok(Err(m)) => m,
        Err(p) => format!("core panic: {}", p.downcast_ref::<String>().cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()),
    };
    if !env.exception_check().unwrap_or(false) {
        let _ = env.throw_new("java/lang/RuntimeException", msg);
    }
    T::default()
}

fn string(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    if s.is_null() {
        return Ok(String::new());
    }
    env.get_string(s).map(|s| s.into()).map_err(|e| e.to_string())
}

fn json_args(env: &mut JNIEnv, s: &JString) -> Result<Vec<Value>, String> {
    phonon_api::json::parse_args(&string(env, s)?)
}

fn blobs(env: &mut JNIEnv, arr: &JObjectArray) -> Result<Vec<Vec<u8>>, String> {
    if arr.is_null() {
        return Ok(vec![]);
    }
    let n = env.get_array_length(arr).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let o = env.get_object_array_element(arr, i).map_err(|e| e.to_string())?;
        let b = JByteArray::from(o);
        out.push(if b.is_null() { vec![] } else { env.convert_byte_array(&b).map_err(|e| e.to_string())? });
        env.delete_local_ref(b).ok();
    }
    Ok(out)
}

fn bytes_in(env: &mut JNIEnv, b: &JByteArray) -> Result<Vec<u8>, String> {
    if b.is_null() { Ok(vec![]) } else { env.convert_byte_array(b).map_err(|e| e.to_string()) }
}

fn to_jstring(env: &mut JNIEnv, s: &str) -> Result<jstring, String> {
    env.new_string(s).map(|j| j.into_raw()).map_err(|e| e.to_string())
}

fn to_jbytes(env: &mut JNIEnv, b: &[u8]) -> Result<jbyteArray, String> {
    env.byte_array_from_slice(b).map(|j| j.into_raw()).map_err(|e| e.to_string())
}

fn out_string(env: &mut JNIEnv, o: Out) -> Result<jstring, String> {
    match o {
        Out::Str(s) => to_jstring(env, &s),
        Out::Bytes(_) => Err("this call returns bytes (callBytes)".into()),
    }
}

fn out_bytes(env: &mut JNIEnv, o: Out) -> Result<jbyteArray, String> {
    match o {
        Out::Bytes(b) => to_jbytes(env, &b),
        Out::Str(s) => to_jbytes(env, s.as_bytes()),
    }
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_callStr<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, name: JString<'l>, args: JString<'l>, data: JObjectArray<'l>) -> jstring {
    guard(&mut env, |env| {
        let (n, a, b) = (string(env, &name)?, json_args(env, &args)?, blobs(env, &data)?);
        let o = call(&n, &Args(&a), &b)?;
        out_string(env, o)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_callBytes<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, name: JString<'l>, args: JString<'l>, data: JObjectArray<'l>) -> jbyteArray {
    guard(&mut env, |env| {
        let (n, a, b) = (string(env, &name)?, json_args(env, &args)?, blobs(env, &data)?);
        let o = call(&n, &Args(&a), &b)?;
        out_bytes(env, o)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_txNew<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jlong {
    guard(&mut env, |_| Ok(session().tx_new()))
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_txFree<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong) {
    guard(&mut env, |_| {
        session().tx_free(h);
        Ok(())
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_txCallStr<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, name: JString<'l>, args: JString<'l>, data: JObjectArray<'l>) -> jstring {
    guard(&mut env, |env| {
        let (n, a, b) = (string(env, &name)?, json_args(env, &args)?, blobs(env, &data)?);
        let o = session().tx_call(h, &n, &Args(&a), &b)?;
        out_string(env, o)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_txCallBytes<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, name: JString<'l>, args: JString<'l>, data: JObjectArray<'l>) -> jbyteArray {
    guard(&mut env, |env| {
        let (n, a, b) = (string(env, &name)?, json_args(env, &args)?, blobs(env, &data)?);
        let o = session().tx_call(h, &n, &Args(&a), &b)?;
        out_bytes(env, o)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxNew<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jlong {
    guard(&mut env, |_| Ok(session().rx_new()))
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFree<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong) {
    guard(&mut env, |_| {
        session().rx_free(h);
        Ok(())
    })
}

/// Hand every waiting event of receiver h to listener.onEvent(kind, json).
fn deliver(env: &mut JNIEnv, r: &Receiver, listener: &JObject) -> Result<(), String> {
    while let Some(e) = r.next_event() {
        let (kind, js) = (e.kind(), e.json());
        if listener.is_null() {
            continue;
        }
        let r = env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            let k = env.new_string(kind)?;
            let j = env.new_string(&js)?;
            env.call_method(listener, "onEvent", "(Ljava/lang/String;Ljava/lang/String;)V",
                            &[JValue::Object(&k), JValue::Object(&j)])?;
            Ok(())
        });
        if let Err(e) = r {
            // the listener threw: leave its exception pending for the Kotlin caller
            return Err(format!("listener: {e}"));
        }
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFeed<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, pcm: JByteArray<'l>, listener: JObject<'l>) {
    guard(&mut env, |env| {
        let r = receiver(h)?;
        r.feed(&phonon_api::pcm16(&bytes_in(env, &pcm)?));
        deliver(env, &r, &listener)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFeedWav<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, wav: JByteArray<'l>, listener: JObject<'l>) {
    guard(&mut env, |env| {
        let r = receiver(h)?;
        let data = bytes_in(env, &wav)?;
        Ok(r.feed_wav(&data, &mut || deliver(env, &r, &listener).map_err(phonon_api::Error::Core))?)
    })
}

/// The next bytes of a WAV file being opened (P6: read piece by piece, any size).
#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFeedWavChunk<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, bytes: JByteArray<'l>, listener: JObject<'l>) {
    guard(&mut env, |env| {
        let r = receiver(h)?;
        let data = bytes_in(env, &bytes)?;
        Ok(r.wav_chunk(&data, &mut || deliver(env, &r, &listener).map_err(phonon_api::Error::Core))?)
    })
}

/// The end of the WAV file being opened: the rest, then flush.
#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFeedWavEnd<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, listener: JObject<'l>) {
    guard(&mut env, |env| {
        let r = receiver(h)?;
        Ok(r.wav_end(&mut || deliver(env, &r, &listener).map_err(phonon_api::Error::Core))?)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxFlush<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, listener: JObject<'l>) {
    guard(&mut env, |env| {
        let r = receiver(h)?;
        r.flush();
        deliver(env, &r, &listener)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxCallStr<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, name: JString<'l>, args: JString<'l>) -> jstring {
    guard(&mut env, |env| {
        let (n, a) = (string(env, &name)?, json_args(env, &args)?);
        let o = session().rx_call(h, &n, &Args(&a))?;
        out_string(env, o)
    })
}

#[no_mangle]
pub extern "system" fn Java_org_phonon_app_Core_rxCallBytes<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, h: jlong, name: JString<'l>, args: JString<'l>) -> jbyteArray {
    guard(&mut env, |env| {
        let (n, a) = (string(env, &name)?, json_args(env, &args)?);
        let o = session().rx_call(h, &n, &Args(&a))?;
        out_bytes(env, o)
    })
}
