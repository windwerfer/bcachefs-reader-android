// SPDX-License-Identifier: GPL-2.0-only
//! Android's list of disks and volumes, asked of its `StorageManager` on the calling Java thread. The methods are not in the public
//! SDK, but Android lets apps call them (`@UnsupportedAppUsage` without a limit, in Android 10 to 16; choices.md,
//! 2026-12-28), and may stop to: then the table of mounts must do ([`vold::mounted`]).

use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use abfs_android_glue::{Priority, log};
use jni_sys::{jclass, jint, jmethodID, jobject, jvalue};

use super::{Env, Jni, Pending};
use crate::error::Kind;
use crate::vold::{self, Disk, Word};

/// The most disks and volumes that are looked at: more is nonsense.
const MOST: jint = 256;
/// Room for the local references of one question; those of a list's items are dropped one by one.
const FRAME: jint = 64;

/// What Android says of its USB disks. After a failure the next question is asked again: one answer that did not
/// come must not end in a disk taken from a check.
pub(super) fn ask(env: &Env) -> Word {
    const NOT_ASKED: u8 = 0;
    const READ: u8 = 1;
    const FAILED: u8 = 2;
    static LAST: AtomicU8 = AtomicU8::new(NOT_ASKED);
    match in_frame(env, said) {
        Ok(word) => {
            if LAST.swap(READ, Ordering::Relaxed) != READ {
                log(Priority::Info, "Android's list of disks can be read");
            }
            word
        }
        Err(Pending) => {
            // The first of a row goes to the log, with what Java has thrown.
            if LAST.swap(FAILED, Ordering::Relaxed) != FAILED {
                env.clear("Android's list of disks");
                log(
                    Priority::Warn,
                    "Android's list of disks cannot be read: the table of mounts is looked at",
                );
            } else {
                forget_thrown(env);
            }
            vold::mounted()
        }
    }
}

/// What Java has thrown forgotten, and not told again.
fn forget_thrown(env: &Env) {
    // SAFETY: a valid env; may be called with or without an exception pending.
    unsafe { (env.f().ExceptionClear)(env.0) };
}

fn said(env: &Env) -> Jni<Word> {
    let app = application(env)?;
    // Before the disks: one that is plugged in in between is in the list at most. Not known is an answer too.
    let found = service(env, app, "usb").and_then(|manager| attached(env, manager));
    let (attached, marks) = match found {
        Ok((names, marks)) => (Some(names), marks),
        Err(_) => {
            static TOLD: AtomicBool = AtomicBool::new(false);
            if TOLD.swap(true, Ordering::Relaxed) {
                forget_thrown(env);
            } else {
                env.clear("Android's list of USB devices");
            }
            (None, Vec::new())
        }
    };
    let list = disks(env, service(env, app, "storage")?)?;
    Ok(Word::Disks {
        list,
        attached,
        marks,
    })
}

/// The USB devices that have a disk, from the app's `UsbManager` @manager: each name, and vendor and product
/// where both fit in 16 bits. Those two need no USB permission. A name whose ids do not fit is still attached.
fn attached(env: &Env, manager: jobject) -> Jni<(Vec<String>, Vec<vold::UsbName>)> {
    /// `UsbConstants.USB_CLASS_MASS_STORAGE`.
    const MASS_STORAGE: jint = 8;
    let list = env.class(c"android/hardware/usb/UsbManager")?;
    let get_list = env.method(list, c"getDeviceList", c"()Ljava/util/HashMap;")?;
    // SAFETY: `UsbManager.getDeviceList()` on a UsbManager.
    let map = env
        .non_null(unsafe { (env.f().CallObjectMethodA)(env.0, manager, get_list, ptr::null()) })?;
    let class = env.class(c"java/util/HashMap")?;
    let values = env.method(class, c"values", c"()Ljava/util/Collection;")?;
    // SAFETY: `HashMap.values()` on a HashMap.
    let values =
        env.non_null(unsafe { (env.f().CallObjectMethodA)(env.0, map, values, ptr::null()) })?;
    let class = env.class(c"java/util/Collection")?;
    let to_array = env.method(class, c"toArray", c"()[Ljava/lang/Object;")?;
    // SAFETY: `Collection.toArray()` on a Collection.
    let devices =
        env.non_null(unsafe { (env.f().CallObjectMethodA)(env.0, values, to_array, ptr::null()) })?;
    // SAFETY: @devices is an Object[].
    let n = unsafe { (env.f().GetArrayLength)(env.0, devices) };

    let device = env.class(c"android/hardware/usb/UsbDevice")?;
    let name_of = env.method(device, c"getDeviceName", c"()Ljava/lang/String;")?;
    let vendor_of = env.method(device, c"getVendorId", c"()I")?;
    let product_of = env.method(device, c"getProductId", c"()I")?;
    let count = env.method(device, c"getInterfaceCount", c"()I")?;
    let interface = env.method(
        device,
        c"getInterface",
        c"(I)Landroid/hardware/usb/UsbInterface;",
    )?;
    let class = env.class(c"android/hardware/usb/UsbInterface")?;
    let class_of = env.method(class, c"getInterfaceClass", c"()I")?;
    let mut names = Vec::new();
    let mut marks = Vec::new();
    for i in 0..n.min(MOST) {
        // SAFETY: @i is below the array's length.
        let device = env.non_null(unsafe { (env.f().GetObjectArrayElement)(env.0, devices, i) })?;
        // SAFETY: `UsbDevice.getInterfaceCount()` on a UsbDevice.
        let interfaces = unsafe { (env.f().CallIntMethodA)(env.0, device, count, ptr::null()) };
        env.check()?;
        let mut has_disk = false;
        for i in 0..interfaces.min(MOST) {
            // SAFETY: `UsbDevice.getInterface(int)` on a UsbDevice, @i below its count.
            let one = env.non_null(unsafe {
                (env.f().CallObjectMethodA)(env.0, device, interface, [jvalue { i }].as_ptr())
            })?;
            // SAFETY: `UsbInterface.getInterfaceClass()` on a UsbInterface.
            let is = unsafe { (env.f().CallIntMethodA)(env.0, one, class_of, ptr::null()) };
            env.check()?;
            has_disk |= is == MASS_STORAGE;
            env.drop_local(one);
        }
        if has_disk {
            let name = text_of(env, device, name_of)?.unwrap_or_default();
            // SAFETY: `UsbDevice.getVendorId()` on a UsbDevice.
            let vendor = unsafe { (env.f().CallIntMethodA)(env.0, device, vendor_of, ptr::null()) };
            env.check()?;
            // SAFETY: `UsbDevice.getProductId()` on a UsbDevice.
            let product =
                unsafe { (env.f().CallIntMethodA)(env.0, device, product_of, ptr::null()) };
            env.check()?;
            if let (Ok(vendor), Ok(product)) = (u16::try_from(vendor), u16::try_from(product)) {
                marks.push(vold::UsbName {
                    name: name.clone(),
                    vendor,
                    product,
                });
            }
            names.push(name);
        }
        env.drop_local(device);
    }
    Ok((names, marks))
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

/// Its USB disks, from the app's `StorageManager` @storage.
fn disks(env: &Env, storage: jobject) -> Jni<Vec<Disk>> {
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
                size: vold::size_in(&says),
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

/// The `Application` that Android made for the app.
fn application(env: &Env) -> Jni<jobject> {
    let thread = env.class(c"android/app/ActivityThread")?;
    let current = static_method(
        env,
        thread,
        c"currentApplication",
        c"()Landroid/app/Application;",
    )?;
    // SAFETY: `ActivityThread.currentApplication()`, a static method without parameters.
    env.non_null(unsafe { (env.f().CallStaticObjectMethodA)(env.0, thread, current, ptr::null()) })
}

/// The manager that Android calls @name, for the app @app.
fn service(env: &Env, app: jobject, name: &str) -> Jni<jobject> {
    let context = env.class(c"android/content/Context")?;
    let get = env.method(
        context,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
    )?;
    let name = [jvalue {
        l: env.string(name)?,
    }];
    // SAFETY: `Context.getSystemService(String)` on an Application.
    env.non_null(unsafe { (env.f().CallObjectMethodA)(env.0, app, get, name.as_ptr()) })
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
