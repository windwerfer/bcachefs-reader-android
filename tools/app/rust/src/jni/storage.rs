// SPDX-License-Identifier: GPL-2.0-only
//! Android's list of disks and volumes, asked of its `StorageManager` on the calling Java thread. The methods are not in the public
//! SDK, but Android lets apps call them (`@UnsupportedAppUsage` without a limit, in Android 10 to 16; choices.md,
//! 2026-12-28), and may stop to: then the table of mounts must do ([`vold::mounted`]).

use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use abfs_android_glue::{Priority, log};
use jni_sys::{jclass, jint, jmethodID, jobject, jvalue};

use super::{Env, Jni, Pending};
use crate::error::Kind;
use crate::vold::{self, Disk, Word};

/// The most disks and volumes that are looked at: more is nonsense.
const MOST: jint = 256;
/// Room for the local references of one question; those of a list's items are dropped one by one.
const FRAME: jint = 32;

/// What Android says of its USB disks.
pub(super) fn ask(env: &Env) -> Word {
    static FAILED: AtomicBool = AtomicBool::new(false);
    static TOLD: AtomicBool = AtomicBool::new(false);
    if FAILED.load(Ordering::Relaxed) {
        return vold::mounted();
    }
    match in_frame(env, disks) {
        Ok(disks) => {
            if !TOLD.swap(true, Ordering::Relaxed) {
                log(Priority::Info, "Android's list of disks can be read");
            }
            Word::Disks(disks)
        }
        Err(Pending) => {
            env.clear("Android's list of disks");
            // Not asked again: each time it would fail with an exception.
            FAILED.store(true, Ordering::Relaxed);
            log(
                Priority::Warn,
                "Android's list of disks cannot be read: from now on only the table of mounts is looked at",
            );
            vold::mounted()
        }
    }
}

/// @f, the local references it makes freed at its end: the thread that asks may never go back to Java.
fn in_frame<T>(env: &Env, f: impl FnOnce(&Env) -> Jni<T>) -> Jni<T> {
    // SAFETY: a valid env with no exception pending.
    if unsafe { (env.f().PushLocalFrame)(env.0, FRAME) } != 0 {
        return Err(Pending);
    }
    let result = f(env);
    // SAFETY: the frame pushed above; may be called with an exception pending.
    unsafe { (env.f().PopLocalFrame)(env.0, ptr::null_mut()) };
    result
}

fn disks(env: &Env) -> Jni<Vec<Disk>> {
    let storage = storage_manager(env)?;
    let manager = env.class(c"android/os/storage/StorageManager")?;
    let info = env.class(c"android/os/storage/DiskInfo")?;
    let volume = env.class(c"android/os/storage/VolumeInfo")?;
    let list_of = c"()Ljava/util/List;";
    let text = c"()Ljava/lang/String;";
    let get_disks = env.method(manager, c"getDisks", list_of)?;
    let get_volumes = env.method(manager, c"getVolumes", list_of)?;
    let is_usb = env.method(info, c"isUsb", c"()Z")?;
    let id = env.method(info, c"getId", text)?;
    let says = env.method(info, c"toString", text)?;
    let disk_of = env.method(volume, c"getDiskId", text)?;
    let state_of = env.method(volume, c"getState", c"()I")?;

    let mut disks = Vec::new();
    each(env, storage, get_disks, |disk| {
        // SAFETY: `DiskInfo.isUsb()` on a DiskInfo.
        let is_usb = unsafe { (env.f().CallBooleanMethodA)(env.0, disk, is_usb, ptr::null()) };
        env.check()?;
        if is_usb {
            let says = text_of(env, disk, says)?.unwrap_or_default();
            disks.push(Disk {
                id: text_of(env, disk, id)?.unwrap_or_default(),
                port: vold::port_in(&says),
                volumes: Vec::new(),
            });
        }
        Ok(())
    })?;
    // After the disks: one that came in between has no disk here, and is there the next time.
    each(env, storage, get_volumes, |volume| {
        // None: the tablet's own.
        let Some(of) = text_of(env, volume, disk_of)? else {
            return Ok(());
        };
        // SAFETY: `VolumeInfo.getState()` on a VolumeInfo.
        let state = unsafe { (env.f().CallIntMethodA)(env.0, volume, state_of, ptr::null()) };
        env.check()?;
        let disk = disks.iter_mut().find(|disk| disk.id == of);
        disk.into_iter().for_each(|disk| disk.volumes.push(state));
        Ok(())
    })?;
    Ok(disks)
}

/// The app's `StorageManager`, by the `Application` that Android made for it.
fn storage_manager(env: &Env) -> Jni<jobject> {
    let thread = env.class(c"android/app/ActivityThread")?;
    let current = static_method(
        env,
        thread,
        c"currentApplication",
        c"()Landroid/app/Application;",
    )?;
    // SAFETY: `ActivityThread.currentApplication()`, a static method without parameters.
    let app = env.non_null(unsafe {
        (env.f().CallStaticObjectMethodA)(env.0, thread, current, ptr::null())
    })?;
    let context = env.class(c"android/content/Context")?;
    let service = env.method(
        context,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
    )?;
    let name = [jvalue {
        l: env.string("storage")?,
    }];
    // SAFETY: `Context.getSystemService(String)` on an Application.
    env.non_null(unsafe { (env.f().CallObjectMethodA)(env.0, app, service, name.as_ptr()) })
}

fn static_method(env: &Env, class: jclass, name: &CStr, sig: &CStr) -> Jni<jmethodID> {
    // SAFETY: a valid env and class, NUL-terminated name and signature.
    env.non_null(unsafe { (env.f().GetStaticMethodID)(env.0, class, name.as_ptr(), sig.as_ptr()) })
}

/// @f on each item of the `List` that @method, one without parameters, of @object gives.
fn each(
    env: &Env,
    object: jobject,
    method: jmethodID,
    mut f: impl FnMut(jobject) -> Jni<()>,
) -> Jni<()> {
    // SAFETY: @method is one of @object's class, without parameters, and gives an object.
    let list =
        env.non_null(unsafe { (env.f().CallObjectMethodA)(env.0, object, method, ptr::null()) })?;
    let class = env.class(c"java/util/List")?;
    let size = env.method(class, c"size", c"()I")?;
    let get = env.method(class, c"get", c"(I)Ljava/lang/Object;")?;
    // SAFETY: `List.size()` on a List.
    let size = unsafe { (env.f().CallIntMethodA)(env.0, list, size, ptr::null()) };
    env.check()?;
    for i in 0..size.min(MOST) {
        // SAFETY: `List.get(int)` on a List, @i below its size.
        let item = env.non_null(unsafe {
            (env.f().CallObjectMethodA)(env.0, list, get, [jvalue { i }].as_ptr())
        })?;
        f(item)?;
        env.drop_local(item);
    }
    Ok(())
}

/// The string that @method, one without parameters, of @object gives.
fn text_of(env: &Env, object: jobject, method: jmethodID) -> Jni<Option<String>> {
    // SAFETY: @method is one of @object's class, without parameters, and gives a String.
    let text = unsafe { (env.f().CallObjectMethodA)(env.0, object, method, ptr::null()) };
    env.check()?;
    if text.is_null() {
        return Ok(None);
    }
    let string = env.rust_string(text, "a text of Android's list of disks", Kind::Internal);
    env.drop_local(text);
    // Not valid text: nonsense, as a call that failed.
    string.map(Some).map_err(|e| {
        e.log();
        Pending
    })
}
