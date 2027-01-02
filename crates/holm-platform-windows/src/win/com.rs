//! Hand-built COM callback objects. `windows-core`'s `implement` macro would pull a second `syn`, which D1 does not
//! allow (findings-pkg-1-2-g3 9), so each callback has a static vtable and this shared `IUnknown`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);

/// One object: its vtable first, as COM reads it.
#[repr(C)]
struct Obj<V: 'static, T> {
    vtbl: &'static V,
    refs: AtomicU32,
    iid: GUID,
    data: T,
}

unsafe extern "system" fn query<V: 'static, T>(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let o = &*(this as *const Obj<V, T>);
        if out.is_null() || iid.is_null() {
            return E_NOINTERFACE;
        }
        if *iid == IUnknown::IID || *iid == o.iid {
            o.refs.fetch_add(1, Ordering::AcqRel);
            *out = this;
            HRESULT(0)
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref<V: 'static, T>(this: *mut c_void) -> u32 {
    unsafe {
        (*(this as *const Obj<V, T>))
            .refs
            .fetch_add(1, Ordering::AcqRel)
            + 1
    }
}

unsafe extern "system" fn release<V: 'static, T>(this: *mut c_void) -> u32 {
    unsafe {
        let n = (*(this as *const Obj<V, T>))
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this as *mut Obj<V, T>));
        }
        n
    }
}

/// The `IUnknown` part of the vtable `V` of an object with data `T`.
pub const fn unknown<V: 'static, T>() -> IUnknown_Vtbl {
    IUnknown_Vtbl {
        QueryInterface: query::<V, T>,
        AddRef: add_ref::<V, T>,
        Release: release::<V, T>,
    }
}

/// A new object as interface `I`; `vtbl` must be the vtable of `I` built with `unknown::<V, T>()`.
pub fn make<I: Interface, V, T: Send + Sync>(vtbl: &'static V, data: T) -> I {
    let p = Box::into_raw(Box::new(Obj {
        vtbl,
        refs: AtomicU32::new(1),
        iid: I::IID,
        data,
    }));
    unsafe { I::from_raw(p.cast()) }
}

/// The data of the object behind `this` in a vtable function of `V`.
///
/// # Safety
/// `this` must be an object made by `make` with the same `V` and `T`.
pub unsafe fn data<'a, V: 'static, T>(this: *mut c_void) -> &'a T {
    unsafe { &(*(this as *const Obj<V, T>)).data }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use windows::Win32::Media::MediaFoundation::{
        IMFSensorActivitiesReportCallback, IMFSensorActivitiesReportCallback_Vtbl,
    };

    struct Probe(Arc<()>);

    unsafe extern "system" fn report(_: *mut c_void, _: *mut c_void) -> HRESULT {
        HRESULT(0)
    }

    static VTBL: IMFSensorActivitiesReportCallback_Vtbl = IMFSensorActivitiesReportCallback_Vtbl {
        base__: unknown::<IMFSensorActivitiesReportCallback_Vtbl, Probe>(),
        OnActivitiesReport: report,
    };

    #[test]
    fn counts_references_and_answers_its_interfaces() {
        let alive = Arc::new(());
        let cb: IMFSensorActivitiesReportCallback = make(&VTBL, Probe(alive.clone()));
        let d = unsafe { data::<IMFSensorActivitiesReportCallback_Vtbl, Probe>(cb.as_raw()) };
        assert!(Arc::ptr_eq(&d.0, &alive));
        let u: IUnknown = cb.cast().unwrap();
        let again: IMFSensorActivitiesReportCallback = u.cast().unwrap();
        assert!(
            again
                .cast::<windows::Win32::System::Com::IStream>()
                .is_err()
        );
        assert_eq!(Arc::strong_count(&alive), 2);
        drop((cb, u, again));
        assert_eq!(Arc::strong_count(&alive), 1, "freed at the last release");
    }
}
