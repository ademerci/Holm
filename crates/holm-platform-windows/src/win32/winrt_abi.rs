//! ABI-accurate WinRT `IInspectable` interfaces, `IUnknown` delegates/async waiters,
//! and runtime-class activators built directly on `windows-core 0.62.2` + `windows-sys 0.61.2`.
//!
//! All vtable layouts, interface IIDs, and `RuntimeType` signatures match `windows 0.62.2`
//! (`Windows.Media.Control`, `Windows.Devices.Geolocation`, `Windows.Devices.Radios`,
//! `Windows.Media.Ocr`, `Windows.Graphics.Imaging`, `Windows.Storage`,
//! `Windows.UI.Notifications.Management`, `Windows.Networking.Connectivity`).

#![allow(non_upper_case_globals)] // WinRT enum values keep their Windows names.
#![allow(
    non_snake_case,
    non_camel_case_types,
    dead_code,
    clippy::upper_case_acronyms
)]

use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows_core::imp::{
    ConstBuffer, FactoryCache, IAgileObject, IGenericFactory, IMarshal, RefCount, define_interface,
    interface_hierarchy, marshaler, required_hierarchy,
};
use windows_core::{
    AbiType, GUID, HRESULT, HSTRING, IInspectable, IInspectable_Vtbl, IUnknown, IUnknown_Vtbl,
    Interface, Param, Ref, Result, RuntimeName, RuntimeType, Type, TypeKind,
};

// ============================================================================
// Foundation primitives, Async, Collections, Delegates
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateTime {
    pub UniversalTime: i64,
}
impl TypeKind for DateTime {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for DateTime {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"struct(Windows.Foundation.DateTime;i8)");
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeSpan {
    pub Duration: i64,
}
impl TypeKind for TimeSpan {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for TimeSpan {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"struct(Windows.Foundation.TimeSpan;i8)");
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub Width: f32,
    pub Height: f32,
}
impl TypeKind for Size {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for Size {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"struct(Windows.Foundation.Size;f4;f4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AsyncStatus(pub i32);
impl AsyncStatus {
    pub const Started: Self = Self(0);
    pub const Completed: Self = Self(1);
    pub const Canceled: Self = Self(2);
    pub const Error: Self = Self(3);
}
impl TypeKind for AsyncStatus {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for AsyncStatus {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Foundation.AsyncStatus;i4)");
}

define_interface!(
    IClosable,
    IClosable_Vtbl,
    0x30d5a829_7fa4_4026_83bb_d75bae4ea99e
);
interface_hierarchy!(IClosable, IUnknown, IInspectable);
#[repr(C)]
pub struct IClosable_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Close: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}
impl IClosable {
    pub fn Close(&self) -> Result<()> {
        unsafe { (Interface::vtable(self).Close)(Interface::as_raw(self)).ok() }
    }
}
impl RuntimeType for IClosable {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

define_interface!(
    IAsyncInfo,
    IAsyncInfo_Vtbl,
    0x00000036_0000_0000_c000_000000000046
);
interface_hierarchy!(IAsyncInfo, IUnknown, IInspectable);
#[repr(C)]
pub struct IAsyncInfo_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Id: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub Status: unsafe extern "system" fn(*mut c_void, *mut AsyncStatus) -> HRESULT,
    pub ErrorCode: unsafe extern "system" fn(*mut c_void, *mut HRESULT) -> HRESULT,
    pub Cancel: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub Close: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}
impl IAsyncInfo {
    pub fn Status(&self) -> Result<AsyncStatus> {
        unsafe {
            let mut result__ = AsyncStatus::default();
            (Interface::vtable(self).Status)(Interface::as_raw(self), &mut result__)
                .map(|| result__)
        }
    }

    pub fn Cancel(&self) -> Result<()> {
        unsafe { (Interface::vtable(self).Cancel)(Interface::as_raw(self)).ok() }
    }
}
impl RuntimeType for IAsyncInfo {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

const HRESULT_TIMEOUT: HRESULT = HRESULT(0x8007_05B4u32 as i32);

struct Waiter(Arc<(Mutex<bool>, Condvar)>);
struct WaiterSignaler(Arc<(Mutex<bool>, Condvar)>);

impl Waiter {
    fn new() -> Result<(Self, WaiterSignaler)> {
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        Ok((Self(Arc::clone(&state)), WaiterSignaler(state)))
    }

    fn wait(&self) {
        let (lock, cvar) = &*self.0;
        let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            done = cvar.wait(done).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn wait_timeout(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.0;
        let done = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (done, _) = cvar
            .wait_timeout_while(done, timeout, |ready| !*ready)
            .unwrap_or_else(|e| e.into_inner());
        *done
    }
}
impl WaiterSignaler {
    fn signal(&self) {
        let (lock, cvar) = &*self.0;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }
}

define_interface!(
    AsyncActionCompletedHandler,
    AsyncActionCompletedHandler_Vtbl,
    0xa4ed5c81_76c9_40bd_8be6_b1d90fb20ae7
);
impl RuntimeType for AsyncActionCompletedHandler {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct AsyncActionCompletedHandler_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub Invoke: unsafe extern "system" fn(*mut c_void, *mut c_void, AsyncStatus) -> HRESULT,
}
#[repr(C)]
struct AsyncActionCompletedHandlerBox<
    F: Fn(Ref<'_, IAsyncAction>, AsyncStatus) -> Result<()> + Send + 'static,
> {
    vtable: *const AsyncActionCompletedHandler_Vtbl,
    invoke: F,
    count: RefCount,
}
impl<F: Fn(Ref<'_, IAsyncAction>, AsyncStatus) -> Result<()> + Send + 'static>
    AsyncActionCompletedHandlerBox<F>
{
    const VTABLE: AsyncActionCompletedHandler_Vtbl = AsyncActionCompletedHandler_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::QueryInterface,
            AddRef: Self::AddRef,
            Release: Self::Release,
        },
        Invoke: Self::Invoke,
    };
    unsafe extern "system" fn QueryInterface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        unsafe {
            let this = this as *mut *mut c_void as *mut Self;
            if iid.is_null() || interface.is_null() {
                return HRESULT(-2147467261);
            }
            *interface = if *iid == AsyncActionCompletedHandler::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                &mut (*this).vtable as *mut _ as _
            } else if *iid == IMarshal::IID {
                (*this).count.add_ref();
                return marshaler(IUnknown::from_raw(this.cast()), interface);
            } else {
                ptr::null_mut()
            };
            if (*interface).is_null() {
                HRESULT(-2147467262)
            } else {
                (*this).count.add_ref();
                HRESULT(0)
            }
        }
    }
    unsafe extern "system" fn AddRef(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }
    unsafe extern "system" fn Release(this: *mut c_void) -> u32 {
        unsafe {
            let this = this as *mut Self;
            let remaining = (*this).count.release();
            if remaining == 0 {
                let _ = windows_core::imp::Box::from_raw(this);
            }
            remaining
        }
    }
    unsafe extern "system" fn Invoke(
        this: *mut c_void,
        asyncinfo: *mut c_void,
        asyncstatus: AsyncStatus,
    ) -> HRESULT {
        unsafe {
            let this = &*(this as *const Self);
            (this.invoke)(core::mem::transmute_copy(&asyncinfo), asyncstatus).into()
        }
    }
}
impl AsyncActionCompletedHandler {
    pub fn new<F: Fn(Ref<'_, IAsyncAction>, AsyncStatus) -> Result<()> + Send + 'static>(
        invoke: F,
    ) -> Self {
        let com = AsyncActionCompletedHandlerBox {
            vtable: &AsyncActionCompletedHandlerBox::<F>::VTABLE,
            count: RefCount::new(1),
            invoke,
        };
        unsafe { core::mem::transmute(windows_core::imp::Box::new(com)) }
    }
}

define_interface!(
    IAsyncAction,
    IAsyncAction_Vtbl,
    0x5a648006_843a_4da9_865b_9d26e5dfad7b
);
interface_hierarchy!(IAsyncAction, IUnknown, IInspectable);
required_hierarchy!(IAsyncAction, IAsyncInfo);
impl RuntimeType for IAsyncAction {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IAsyncAction_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetCompleted: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Completed: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetResults: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}
impl IAsyncAction {
    pub fn Status(&self) -> Result<AsyncStatus> {
        let info: IAsyncInfo = Interface::cast(self)?;
        info.Status()
    }
    pub fn SetCompleted<P0: Param<AsyncActionCompletedHandler>>(&self, handler: P0) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetCompleted)(Interface::as_raw(self), handler.param().abi())
                .ok()
        }
    }
    pub fn GetResults(&self) -> Result<()> {
        unsafe { (Interface::vtable(self).GetResults)(Interface::as_raw(self)).ok() }
    }
    pub fn get(&self) -> Result<()> {
        if self.Status()? == AsyncStatus::Started {
            let (waiter, signaler) = Waiter::new()?;
            self.SetCompleted(&AsyncActionCompletedHandler::new(move |_, _| {
                signaler.signal();
                Ok(())
            }))?;
            waiter.wait();
        }
        self.GetResults()
    }
    pub fn get_timeout(&self, timeout: Duration) -> Result<()> {
        if self.Status()? == AsyncStatus::Started {
            if timeout.is_zero() {
                if let Ok(info) = Interface::cast::<IAsyncInfo>(self) {
                    let _ = info.Cancel();
                }
                return Err(windows_core::Error::from_hresult(HRESULT_TIMEOUT));
            }
            let (waiter, signaler) = Waiter::new()?;
            self.SetCompleted(&AsyncActionCompletedHandler::new(move |_, _| {
                signaler.signal();
                Ok(())
            }))?;
            if !waiter.wait_timeout(timeout) {
                if let Ok(info) = Interface::cast::<IAsyncInfo>(self) {
                    let _ = info.Cancel();
                }
                return Err(windows_core::Error::from_hresult(HRESULT_TIMEOUT));
            }
        }
        self.GetResults()
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AsyncOperationCompletedHandler<TResult: RuntimeType + 'static>(
    IUnknown,
    PhantomData<TResult>,
);
unsafe impl<TResult: RuntimeType + 'static> Interface for AsyncOperationCompletedHandler<TResult> {
    type Vtable = AsyncOperationCompletedHandler_Vtbl<TResult>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<TResult: RuntimeType + 'static> RuntimeType for AsyncOperationCompletedHandler<TResult> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({fcdcf02c-e5d8-4478-915a-4d90b74b83a5}")
        .push_slice(b";")
        .push_other(TResult::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct AsyncOperationCompletedHandler_Vtbl<TResult: RuntimeType + 'static> {
    pub base__: IUnknown_Vtbl,
    pub Invoke: unsafe extern "system" fn(*mut c_void, *mut c_void, AsyncStatus) -> HRESULT,
    pub TResult: PhantomData<TResult>,
}
#[repr(C)]
struct AsyncOperationCompletedHandlerBox<
    TResult: RuntimeType + 'static,
    F: Fn(Ref<'_, IAsyncOperation<TResult>>, AsyncStatus) -> Result<()> + Send + 'static,
> {
    vtable: *const AsyncOperationCompletedHandler_Vtbl<TResult>,
    invoke: F,
    count: RefCount,
}
impl<
    TResult: RuntimeType + 'static,
    F: Fn(Ref<'_, IAsyncOperation<TResult>>, AsyncStatus) -> Result<()> + Send + 'static,
> AsyncOperationCompletedHandlerBox<TResult, F>
{
    const VTABLE: AsyncOperationCompletedHandler_Vtbl<TResult> =
        AsyncOperationCompletedHandler_Vtbl {
            base__: IUnknown_Vtbl {
                QueryInterface: Self::QueryInterface,
                AddRef: Self::AddRef,
                Release: Self::Release,
            },
            Invoke: Self::Invoke,
            TResult: PhantomData,
        };
    unsafe extern "system" fn QueryInterface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        unsafe {
            let this = this as *mut *mut c_void as *mut Self;
            if iid.is_null() || interface.is_null() {
                return HRESULT(-2147467261);
            }
            *interface = if *iid == AsyncOperationCompletedHandler::<TResult>::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                &mut (*this).vtable as *mut _ as _
            } else if *iid == IMarshal::IID {
                (*this).count.add_ref();
                return marshaler(IUnknown::from_raw(this.cast()), interface);
            } else {
                ptr::null_mut()
            };
            if (*interface).is_null() {
                HRESULT(-2147467262)
            } else {
                (*this).count.add_ref();
                HRESULT(0)
            }
        }
    }
    unsafe extern "system" fn AddRef(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }
    unsafe extern "system" fn Release(this: *mut c_void) -> u32 {
        unsafe {
            let this = this as *mut Self;
            let remaining = (*this).count.release();
            if remaining == 0 {
                let _ = windows_core::imp::Box::from_raw(this);
            }
            remaining
        }
    }
    unsafe extern "system" fn Invoke(
        this: *mut c_void,
        asyncinfo: *mut c_void,
        asyncstatus: AsyncStatus,
    ) -> HRESULT {
        unsafe {
            let this = &*(this as *const Self);
            (this.invoke)(core::mem::transmute_copy(&asyncinfo), asyncstatus).into()
        }
    }
}
impl<TResult: RuntimeType + 'static> AsyncOperationCompletedHandler<TResult> {
    pub fn new<
        F: Fn(Ref<'_, IAsyncOperation<TResult>>, AsyncStatus) -> Result<()> + Send + 'static,
    >(
        invoke: F,
    ) -> Self {
        let com = AsyncOperationCompletedHandlerBox {
            vtable: &AsyncOperationCompletedHandlerBox::<TResult, F>::VTABLE,
            count: RefCount::new(1),
            invoke,
        };
        unsafe { core::mem::transmute(windows_core::imp::Box::new(com)) }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IAsyncOperation<TResult: RuntimeType + 'static>(IUnknown, PhantomData<TResult>);
impl<TResult: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown>
    for IAsyncOperation<TResult>
{
}
impl<TResult: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable>
    for IAsyncOperation<TResult>
{
}
impl<TResult: RuntimeType + 'static> windows_core::imp::CanInto<IAsyncInfo>
    for IAsyncOperation<TResult>
{
    const QUERY: bool = true;
}
unsafe impl<TResult: RuntimeType + 'static> Interface for IAsyncOperation<TResult> {
    type Vtable = IAsyncOperation_Vtbl<TResult>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<TResult: RuntimeType + 'static> RuntimeType for IAsyncOperation<TResult> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({9fc2b0bb-e446-44e2-aa61-9cab8f636af2}")
        .push_slice(b";")
        .push_other(TResult::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IAsyncOperation_Vtbl<TResult: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub SetCompleted: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Completed: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetResults: unsafe extern "system" fn(*mut c_void, *mut AbiType<TResult>) -> HRESULT,
    pub TResult: PhantomData<TResult>,
}
impl<TResult: RuntimeType + 'static> IAsyncOperation<TResult> {
    pub fn Status(&self) -> Result<AsyncStatus> {
        let info: IAsyncInfo = Interface::cast(self)?;
        info.Status()
    }
    pub fn SetCompleted<P0: Param<AsyncOperationCompletedHandler<TResult>>>(
        &self,
        handler: P0,
    ) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetCompleted)(Interface::as_raw(self), handler.param().abi())
                .ok()
        }
    }
    pub fn GetResults(&self) -> Result<TResult> {
        unsafe {
            let mut result__: AbiType<TResult> = core::mem::zeroed();
            (Interface::vtable(self).GetResults)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
    pub fn get(&self) -> Result<TResult> {
        if self.Status()? == AsyncStatus::Started {
            let (waiter, signaler) = Waiter::new()?;
            self.SetCompleted(&AsyncOperationCompletedHandler::<TResult>::new(
                move |_, _| {
                    signaler.signal();
                    Ok(())
                },
            ))?;
            waiter.wait();
        }
        self.GetResults()
    }
    pub fn get_timeout(&self, timeout: Duration) -> Result<TResult> {
        if self.Status()? == AsyncStatus::Started {
            if timeout.is_zero() {
                if let Ok(info) = Interface::cast::<IAsyncInfo>(self) {
                    let _ = info.Cancel();
                }
                return Err(windows_core::Error::from_hresult(HRESULT_TIMEOUT));
            }
            let (waiter, signaler) = Waiter::new()?;
            self.SetCompleted(&AsyncOperationCompletedHandler::<TResult>::new(
                move |_, _| {
                    signaler.signal();
                    Ok(())
                },
            ))?;
            if !waiter.wait_timeout(timeout) {
                if let Ok(info) = Interface::cast::<IAsyncInfo>(self) {
                    let _ = info.Cancel();
                }
                return Err(windows_core::Error::from_hresult(HRESULT_TIMEOUT));
            }
        }
        self.GetResults()
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypedEventHandler<TSender: RuntimeType + 'static, TResult: RuntimeType + 'static>(
    IUnknown,
    PhantomData<TSender>,
    PhantomData<TResult>,
);
unsafe impl<TSender: RuntimeType + 'static, TResult: RuntimeType + 'static> Interface
    for TypedEventHandler<TSender, TResult>
{
    type Vtable = TypedEventHandler_Vtbl<TSender, TResult>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<TSender: RuntimeType + 'static, TResult: RuntimeType + 'static> RuntimeType
    for TypedEventHandler<TSender, TResult>
{
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({9de1c534-6ae1-11e0-84e1-18a905bcc53f}")
        .push_slice(b";")
        .push_other(TSender::SIGNATURE)
        .push_slice(b";")
        .push_other(TResult::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct TypedEventHandler_Vtbl<TSender: RuntimeType + 'static, TResult: RuntimeType + 'static> {
    pub base__: IUnknown_Vtbl,
    pub Invoke:
        unsafe extern "system" fn(*mut c_void, AbiType<TSender>, AbiType<TResult>) -> HRESULT,
    pub TSender: PhantomData<TSender>,
    pub TResult: PhantomData<TResult>,
}
#[repr(C)]
struct TypedEventHandlerBox<
    TSender: RuntimeType + 'static,
    TResult: RuntimeType + 'static,
    F: Fn(Ref<'_, TSender>, Ref<'_, TResult>) -> Result<()> + Send + 'static,
> {
    vtable: *const TypedEventHandler_Vtbl<TSender, TResult>,
    invoke: F,
    count: RefCount,
}
impl<
    TSender: RuntimeType + 'static,
    TResult: RuntimeType + 'static,
    F: Fn(Ref<'_, TSender>, Ref<'_, TResult>) -> Result<()> + Send + 'static,
> TypedEventHandlerBox<TSender, TResult, F>
{
    const VTABLE: TypedEventHandler_Vtbl<TSender, TResult> = TypedEventHandler_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::QueryInterface,
            AddRef: Self::AddRef,
            Release: Self::Release,
        },
        Invoke: Self::Invoke,
        TSender: PhantomData,
        TResult: PhantomData,
    };
    unsafe extern "system" fn QueryInterface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        unsafe {
            let this = this as *mut *mut c_void as *mut Self;
            if iid.is_null() || interface.is_null() {
                return HRESULT(-2147467261);
            }
            *interface = if *iid == TypedEventHandler::<TSender, TResult>::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                &mut (*this).vtable as *mut _ as _
            } else if *iid == IMarshal::IID {
                (*this).count.add_ref();
                return marshaler(IUnknown::from_raw(this.cast()), interface);
            } else {
                ptr::null_mut()
            };
            if (*interface).is_null() {
                HRESULT(-2147467262)
            } else {
                (*this).count.add_ref();
                HRESULT(0)
            }
        }
    }
    unsafe extern "system" fn AddRef(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }
    unsafe extern "system" fn Release(this: *mut c_void) -> u32 {
        unsafe {
            let this = this as *mut Self;
            let remaining = (*this).count.release();
            if remaining == 0 {
                let _ = windows_core::imp::Box::from_raw(this);
            }
            remaining
        }
    }
    unsafe extern "system" fn Invoke(
        this: *mut c_void,
        sender: AbiType<TSender>,
        args: AbiType<TResult>,
    ) -> HRESULT {
        unsafe {
            let this = &*(this as *const Self);
            (this.invoke)(
                core::mem::transmute_copy(&sender),
                core::mem::transmute_copy(&args),
            )
            .into()
        }
    }
}
impl<TSender: RuntimeType + 'static, TResult: RuntimeType + 'static>
    TypedEventHandler<TSender, TResult>
{
    pub fn new<F: Fn(Ref<'_, TSender>, Ref<'_, TResult>) -> Result<()> + Send + 'static>(
        invoke: F,
    ) -> Self {
        let com = TypedEventHandlerBox {
            vtable: &TypedEventHandlerBox::<TSender, TResult, F>::VTABLE,
            count: RefCount::new(1),
            invoke,
        };
        unsafe { core::mem::transmute(windows_core::imp::Box::new(com)) }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IVectorView<T: RuntimeType + 'static>(IUnknown, PhantomData<T>);
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown> for IVectorView<T> {}
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable> for IVectorView<T> {}
unsafe impl<T: RuntimeType + 'static> Interface for IVectorView<T> {
    type Vtable = IVectorView_Vtbl<T>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<T: RuntimeType + 'static> RuntimeType for IVectorView<T> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({bbe1fa4c-b0e3-4583-baef-1f1b2e483e56}")
        .push_slice(b";")
        .push_other(T::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IVectorView_Vtbl<T: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub GetAt: unsafe extern "system" fn(*mut c_void, u32, *mut AbiType<T>) -> HRESULT,
    pub Size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub IndexOf: unsafe extern "system" fn(*mut c_void, AbiType<T>, *mut u32, *mut bool) -> HRESULT,
    pub GetMany:
        unsafe extern "system" fn(*mut c_void, u32, u32, *mut AbiType<T>, *mut u32) -> HRESULT,
    pub T: PhantomData<T>,
}
impl<T: RuntimeType + 'static> IVectorView<T> {
    pub fn Size(&self) -> Result<u32> {
        unsafe {
            let mut result__ = 0u32;
            (Interface::vtable(self).Size)(Interface::as_raw(self), &mut result__).map(|| result__)
        }
    }
    pub fn GetAt(&self, index: u32) -> Result<T> {
        unsafe {
            let mut result__: AbiType<T> = core::mem::zeroed();
            (Interface::vtable(self).GetAt)(Interface::as_raw(self), index, &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IReference<T: RuntimeType + 'static>(IUnknown, PhantomData<T>);
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown> for IReference<T> {}
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable> for IReference<T> {}
unsafe impl<T: RuntimeType + 'static> Interface for IReference<T> {
    type Vtable = IReference_Vtbl<T>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<T: RuntimeType + 'static> RuntimeType for IReference<T> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({61c17706-2d65-11e0-9ae8-d48564015472}")
        .push_slice(b";")
        .push_other(T::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IReference_Vtbl<T: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub Value: unsafe extern "system" fn(*mut c_void, *mut AbiType<T>) -> HRESULT,
    pub T: PhantomData<T>,
}
impl<T: RuntimeType + 'static> IReference<T> {
    pub fn Value(&self) -> Result<T> {
        unsafe {
            let mut result__: AbiType<T> = core::mem::zeroed();
            (Interface::vtable(self).Value)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
}

// ============================================================================
// Windows.Storage & Windows.Storage.Streams
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputStreamOptions(pub u32);
impl InputStreamOptions {
    pub const Partial: Self = Self(1);
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FileAccessMode(pub i32);
impl FileAccessMode {
    pub const Read: Self = Self(0);
}

define_interface!(
    IBuffer,
    IBuffer_Vtbl,
    0x905a0fe0_bc53_11df_8c49_001e4fc686da
);
interface_hierarchy!(IBuffer, IUnknown, IInspectable);
impl RuntimeType for IBuffer {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IBuffer_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Capacity: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub Length: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetLength: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
}
impl IBuffer {
    pub fn Length(&self) -> Result<u32> {
        unsafe {
            let mut v = 0u32;
            (Interface::vtable(self).Length)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
}

define_interface!(
    IBufferByteAccess,
    IBufferByteAccess_Vtbl,
    0x905a0fef_bc53_11df_8c49_001e4fc686da
);
interface_hierarchy!(IBufferByteAccess, IUnknown);
#[repr(C)]
pub struct IBufferByteAccess_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub Buffer: unsafe extern "system" fn(*mut c_void, *mut *mut u8) -> HRESULT,
}
impl IBufferByteAccess {
    /// # Safety
    /// The pointer is valid only while the buffer object is alive.
    pub unsafe fn Buffer(&self) -> Result<*mut u8> {
        unsafe {
            let mut p = ptr::null_mut();
            (Interface::vtable(self).Buffer)(Interface::as_raw(self), &mut p).map(|| p)
        }
    }
}

define_interface!(
    IBufferFactory,
    IBufferFactory_Vtbl,
    0x71af914d_c10f_484b_bc50_14bc623b3a27
);
#[repr(C)]
pub struct IBufferFactory_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Create: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Buffer(IUnknown);
interface_hierarchy!(Buffer, IUnknown, IInspectable, IBuffer);
unsafe impl Interface for Buffer {
    type Vtable = IBuffer_Vtbl;
    const IID: GUID = IBuffer::IID;
}
impl RuntimeName for Buffer {
    const NAME: &'static str = "Windows.Storage.Streams.Buffer";
}
impl RuntimeType for Buffer {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IBuffer>();
}
impl Buffer {
    pub fn Create(capacity: u32) -> Result<Buffer> {
        static SHARED: FactoryCache<Buffer, IBufferFactory> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut result__ = ptr::null_mut();
            (Interface::vtable(this).Create)(Interface::as_raw(this), capacity, &mut result__)
                .and_then(|| Type::from_abi(result__))
        })
    }
}

define_interface!(
    IInputStream,
    IInputStream_Vtbl,
    0x905a0fe2_bc53_11df_8c49_001e4fc686da
);
interface_hierarchy!(IInputStream, IUnknown, IInspectable);
required_hierarchy!(IInputStream, IClosable);
impl RuntimeType for IInputStream {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IInputStream_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub ReadAsync: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        InputStreamOptions,
        *mut *mut c_void,
    ) -> HRESULT,
}
impl IInputStream {
    pub fn ReadAsync<P0: Param<IBuffer>>(
        &self,
        buffer: P0,
        count: u32,
        options: InputStreamOptions,
    ) -> Result<IBufferReadOperation> {
        unsafe {
            let mut result__ = ptr::null_mut();
            (Interface::vtable(self).ReadAsync)(
                Interface::as_raw(self),
                buffer.param().abi(),
                count,
                options,
                &mut result__,
            )
            .and_then(|| Type::from_abi(result__))
        }
    }
}

/// `IAsyncOperationWithProgress<IBuffer, UInt32>`, what `IInputStream::ReadAsync` returns. It is
/// not an `IAsyncOperation`: its vtable starts with `SetProgress`/`Progress`, so reading it as one
/// called `SetCompleted` with a null handler (a crash in combase) or never completed.
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IBufferReadOperation(IUnknown);
impl windows_core::imp::CanInto<IUnknown> for IBufferReadOperation {}
impl windows_core::imp::CanInto<IInspectable> for IBufferReadOperation {}
impl windows_core::imp::CanInto<IAsyncInfo> for IBufferReadOperation {
    const QUERY: bool = true;
}
unsafe impl Interface for IBufferReadOperation {
    type Vtable = IBufferReadOperation_Vtbl;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl RuntimeType for IBufferReadOperation {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({b5d036d7-e297-498f-ba60-0289e76e23dd}")
        .push_slice(b";")
        .push_other(IBuffer::SIGNATURE)
        .push_slice(b";u4)");
}
#[repr(C)]
pub struct IBufferReadOperation_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetProgress: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Progress: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetCompleted: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Completed: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetResults: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
impl IBufferReadOperation {
    /// Waits for the read by polling `IAsyncInfo::Status` (this delegate type has no handler here).
    pub fn get_timeout(&self, timeout: Duration) -> Result<IBuffer> {
        let info: IAsyncInfo = Interface::cast(self)?;
        let deadline = Instant::now() + timeout;
        let mut nap = Duration::from_millis(1);
        while info.Status()? == AsyncStatus::Started {
            if Instant::now() >= deadline {
                let _ = info.Cancel();
                return Err(windows_core::Error::from_hresult(HRESULT_TIMEOUT));
            }
            std::thread::sleep(nap);
            nap = (nap * 2).min(Duration::from_millis(16));
        }
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetResults)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IRandomAccessStream,
    IRandomAccessStream_Vtbl,
    0x905a0fe1_bc53_11df_8c49_001e4fc686da
);
interface_hierarchy!(IRandomAccessStream, IUnknown, IInspectable);
required_hierarchy!(IRandomAccessStream, IClosable, IInputStream);
impl RuntimeType for IRandomAccessStream {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IRandomAccessStream_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Size: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    pub SetSize: unsafe extern "system" fn(*mut c_void, u64) -> HRESULT,
    pub GetInputStreamAt: unsafe extern "system" fn(*mut c_void, u64, *mut *mut c_void) -> HRESULT,
    pub GetOutputStreamAt: unsafe extern "system" fn(*mut c_void, u64, *mut *mut c_void) -> HRESULT,
    pub Position: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    pub Seek: unsafe extern "system" fn(*mut c_void, u64) -> HRESULT,
    pub CloneStream: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CanRead: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub CanWrite: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
}
impl IRandomAccessStream {
    pub fn Size(&self) -> Result<u64> {
        unsafe {
            let mut size = 0u64;
            (Interface::vtable(self).Size)(Interface::as_raw(self), &mut size).map(|| size)
        }
    }
    pub fn GetInputStreamAt(&self, position: u64) -> Result<IInputStream> {
        unsafe {
            let mut result__ = ptr::null_mut();
            (Interface::vtable(self).GetInputStreamAt)(
                Interface::as_raw(self),
                position,
                &mut result__,
            )
            .and_then(|| Type::from_abi(result__))
        }
    }
    pub fn Seek(&self, position: u64) -> Result<()> {
        unsafe { (Interface::vtable(self).Seek)(Interface::as_raw(self), position).ok() }
    }
}

define_interface!(
    IRandomAccessStreamWithContentType,
    IRandomAccessStreamWithContentType_Vtbl,
    0xcc254827_4b3d_438f_9232_10c76bc7e038
);
interface_hierarchy!(IRandomAccessStreamWithContentType, IUnknown, IInspectable);
required_hierarchy!(
    IRandomAccessStreamWithContentType,
    IClosable,
    IInputStream,
    IRandomAccessStream
);
impl RuntimeType for IRandomAccessStreamWithContentType {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IRandomAccessStreamWithContentType_Vtbl {
    pub base__: IInspectable_Vtbl,
}
impl IRandomAccessStreamWithContentType {
    pub fn Size(&self) -> Result<u64> {
        Interface::cast::<IRandomAccessStream>(self)?.Size()
    }
    pub fn GetInputStreamAt(&self, position: u64) -> Result<IInputStream> {
        Interface::cast::<IRandomAccessStream>(self)?.GetInputStreamAt(position)
    }
    pub fn Seek(&self, position: u64) -> Result<()> {
        Interface::cast::<IRandomAccessStream>(self)?.Seek(position)
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    IRandomAccessStreamReference,
    IRandomAccessStreamReference_Vtbl,
    0x33ee3134_1dd6_4e3a_8067_d1c162e8642b
);
interface_hierarchy!(IRandomAccessStreamReference, IUnknown, IInspectable);
impl RuntimeType for IRandomAccessStreamReference {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IRandomAccessStreamReference_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub OpenReadAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
impl IRandomAccessStreamReference {
    pub fn OpenReadAsync(&self) -> Result<IAsyncOperation<IRandomAccessStreamWithContentType>> {
        unsafe {
            let mut result__ = ptr::null_mut();
            (Interface::vtable(self).OpenReadAsync)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
}

/// Reads an `IRandomAccessStreamReference` completely up to `max_bytes` within `timeout`
/// (optionally resetting stream position before reading).
pub fn read_stream_reference_bounded_with_seek_timeout(
    stream_ref: &IRandomAccessStreamReference,
    max_bytes: usize,
    seek_start: bool,
    timeout: Duration,
) -> Option<Vec<u8>> {
    struct StreamGuard(IRandomAccessStreamWithContentType);
    impl Drop for StreamGuard {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }

    let deadline = Instant::now() + timeout;
    let stream = stream_ref
        .OpenReadAsync()
        .ok()?
        .get_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()?;
    let guard = StreamGuard(stream);
    let size = guard.0.Size().ok()?;
    if size > max_bytes as u64 {
        return None;
    }
    if seek_start {
        let _ = guard.0.Seek(0);
    }
    let input = guard.0.GetInputStreamAt(0).ok()?;
    let chunk_size: u32 = 16 * 1024;
    let buf = Buffer::Create(chunk_size).ok()?;
    let mut out = Vec::with_capacity(size as usize);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let read_buf = input
            .ReadAsync(&buf, chunk_size, InputStreamOptions::Partial)
            .ok()?
            .get_timeout(remaining)
            .ok()?;
        let len = read_buf.Length().ok()? as usize;
        if len == 0 {
            break;
        }
        if out.len() + len > max_bytes {
            return None;
        }
        let access: IBufferByteAccess = Interface::cast(&read_buf).ok()?;
        let ptr = unsafe { access.Buffer().ok()? };
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        out.extend_from_slice(slice);
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Reads an `IRandomAccessStreamReference` completely up to `max_bytes` (returns `None` if empty or larger).
pub fn read_stream_reference_bounded(
    stream_ref: &IRandomAccessStreamReference,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    read_stream_reference_bounded_with_seek_timeout(
        stream_ref,
        max_bytes,
        false,
        Duration::from_secs(10),
    )
}

// ============================================================================
// Windows.Media & Windows.Media.Control (GSMTC)
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaPlaybackAutoRepeatMode(pub i32);
impl MediaPlaybackAutoRepeatMode {
    pub const None: Self = Self(0);
    pub const Track: Self = Self(1);
    pub const List: Self = Self(2);
}
impl TypeKind for MediaPlaybackAutoRepeatMode {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaPlaybackAutoRepeatMode {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.MediaPlaybackAutoRepeatMode;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionPlaybackStatus(pub i32);
impl GlobalSystemMediaTransportControlsSessionPlaybackStatus {
    pub const Playing: Self = Self(4);
}
impl TypeKind for GlobalSystemMediaTransportControlsSessionPlaybackStatus {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for GlobalSystemMediaTransportControlsSessionPlaybackStatus {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(
        b"enum(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus;i4)",
    );
}

// Explicit event-arg structs (no macro paste crate needed)
define_interface!(
    ICurrentSessionChangedEventArgs,
    ICurrentSessionChangedEventArgs_Vtbl,
    0x6969cb39_0bfa_5fe0_8d73_09cc5e5408e1
);
#[repr(C)]
pub struct ICurrentSessionChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentSessionChangedEventArgs(IUnknown);
interface_hierarchy!(CurrentSessionChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for CurrentSessionChangedEventArgs {
    type Vtable = ICurrentSessionChangedEventArgs_Vtbl;
    const IID: GUID = ICurrentSessionChangedEventArgs::IID;
}
impl RuntimeName for CurrentSessionChangedEventArgs {
    const NAME: &'static str = "Windows.Media.Control.CurrentSessionChangedEventArgs";
}
impl RuntimeType for CurrentSessionChangedEventArgs {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, ICurrentSessionChangedEventArgs>();
}

define_interface!(
    ISessionsChangedEventArgs,
    ISessionsChangedEventArgs_Vtbl,
    0xbbf0cd32_42c4_5a58_b317_f34bbfbd26e0
);
#[repr(C)]
pub struct ISessionsChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionsChangedEventArgs(IUnknown);
interface_hierarchy!(SessionsChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for SessionsChangedEventArgs {
    type Vtable = ISessionsChangedEventArgs_Vtbl;
    const IID: GUID = ISessionsChangedEventArgs::IID;
}
impl RuntimeName for SessionsChangedEventArgs {
    const NAME: &'static str = "Windows.Media.Control.SessionsChangedEventArgs";
}
impl RuntimeType for SessionsChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, ISessionsChangedEventArgs>();
}

define_interface!(
    IMediaPropertiesChangedEventArgs,
    IMediaPropertiesChangedEventArgs_Vtbl,
    0x7d3741cb_adf0_5cef_91ba_cfabcdd77678
);
#[repr(C)]
pub struct IMediaPropertiesChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaPropertiesChangedEventArgs(IUnknown);
interface_hierarchy!(MediaPropertiesChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for MediaPropertiesChangedEventArgs {
    type Vtable = IMediaPropertiesChangedEventArgs_Vtbl;
    const IID: GUID = IMediaPropertiesChangedEventArgs::IID;
}
impl RuntimeName for MediaPropertiesChangedEventArgs {
    const NAME: &'static str = "Windows.Media.Control.MediaPropertiesChangedEventArgs";
}
impl RuntimeType for MediaPropertiesChangedEventArgs {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IMediaPropertiesChangedEventArgs>();
}

define_interface!(
    IPlaybackInfoChangedEventArgs,
    IPlaybackInfoChangedEventArgs_Vtbl,
    0x786756c2_bc0d_50a5_8807_054291fef139
);
#[repr(C)]
pub struct IPlaybackInfoChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlaybackInfoChangedEventArgs(IUnknown);
interface_hierarchy!(PlaybackInfoChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for PlaybackInfoChangedEventArgs {
    type Vtable = IPlaybackInfoChangedEventArgs_Vtbl;
    const IID: GUID = IPlaybackInfoChangedEventArgs::IID;
}
impl RuntimeName for PlaybackInfoChangedEventArgs {
    const NAME: &'static str = "Windows.Media.Control.PlaybackInfoChangedEventArgs";
}
impl RuntimeType for PlaybackInfoChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IPlaybackInfoChangedEventArgs>();
}

define_interface!(
    ITimelinePropertiesChangedEventArgs,
    ITimelinePropertiesChangedEventArgs_Vtbl,
    0x29033a2f_c923_5a77_bcaf_055ff415ad32
);
#[repr(C)]
pub struct ITimelinePropertiesChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelinePropertiesChangedEventArgs(IUnknown);
interface_hierarchy!(TimelinePropertiesChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for TimelinePropertiesChangedEventArgs {
    type Vtable = ITimelinePropertiesChangedEventArgs_Vtbl;
    const IID: GUID = ITimelinePropertiesChangedEventArgs::IID;
}
impl RuntimeName for TimelinePropertiesChangedEventArgs {
    const NAME: &'static str = "Windows.Media.Control.TimelinePropertiesChangedEventArgs";
}
impl RuntimeType for TimelinePropertiesChangedEventArgs {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, ITimelinePropertiesChangedEventArgs>();
}

define_interface!(
    IGlobalSystemMediaTransportControlsSessionMediaProperties,
    IGlobalSystemMediaTransportControlsSessionMediaProperties_Vtbl,
    0x68856cf6_adb4_54b2_ac16_05837907acb6
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionMediaProperties_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Title: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Subtitle: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AlbumArtist: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Artist: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AlbumTitle: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TrackNumber: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub Genres: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AlbumTrackCount: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub PlaybackType: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Thumbnail: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionMediaProperties(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSessionMediaProperties {
    type Vtable = IGlobalSystemMediaTransportControlsSessionMediaProperties_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSessionMediaProperties::IID;
}
impl RuntimeName for GlobalSystemMediaTransportControlsSessionMediaProperties {
    const NAME: &'static str =
        "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties";
}
impl RuntimeType for GlobalSystemMediaTransportControlsSessionMediaProperties {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IGlobalSystemMediaTransportControlsSessionMediaProperties>();
}
unsafe impl Send for GlobalSystemMediaTransportControlsSessionMediaProperties {}
unsafe impl Sync for GlobalSystemMediaTransportControlsSessionMediaProperties {}
impl GlobalSystemMediaTransportControlsSessionMediaProperties {
    pub fn Title(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Title)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn AlbumArtist(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).AlbumArtist)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn Artist(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Artist)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn AlbumTitle(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).AlbumTitle)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn Thumbnail(&self) -> Result<IRandomAccessStreamReference> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Thumbnail)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IGlobalSystemMediaTransportControlsSessionPlaybackControls,
    IGlobalSystemMediaTransportControlsSessionPlaybackControls_Vtbl,
    0x6501a3e6_bc7a_503a_bb1b_68f158f3fb03
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionPlaybackControls_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub IsPlayEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsPauseEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsStopEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsRecordEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsFastForwardEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsRewindEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsNextEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsPreviousEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsChannelUpEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsChannelDownEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsPlayPauseToggleEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsShuffleEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsRepeatEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsPlaybackRateEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsPlaybackPositionEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionPlaybackControls(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSessionPlaybackControls,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSessionPlaybackControls {
    type Vtable = IGlobalSystemMediaTransportControlsSessionPlaybackControls_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSessionPlaybackControls::IID;
}
impl RuntimeName for GlobalSystemMediaTransportControlsSessionPlaybackControls {
    const NAME: &'static str =
        "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackControls";
}
impl GlobalSystemMediaTransportControlsSessionPlaybackControls {
    pub fn IsPlayEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsPlayEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
    pub fn IsPauseEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsPauseEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
    pub fn IsPlayPauseToggleEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsPlayPauseToggleEnabled)(Interface::as_raw(self), &mut v)
                .map(|| v)
        }
    }
    pub fn IsNextEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsNextEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
    pub fn IsPreviousEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsPreviousEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
    pub fn IsPlaybackPositionEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsPlaybackPositionEnabled)(Interface::as_raw(self), &mut v)
                .map(|| v)
        }
    }
    pub fn IsShuffleEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsShuffleEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
    pub fn IsRepeatEnabled(&self) -> Result<bool> {
        unsafe {
            let mut v = false;
            (Interface::vtable(self).IsRepeatEnabled)(Interface::as_raw(self), &mut v).map(|| v)
        }
    }
}

define_interface!(
    IGlobalSystemMediaTransportControlsSessionPlaybackInfo,
    IGlobalSystemMediaTransportControlsSessionPlaybackInfo_Vtbl,
    0x94b4b6cf_e8ba_51ad_87a7_c10ade106127
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionPlaybackInfo_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Controls: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub PlaybackStatus: unsafe extern "system" fn(
        *mut c_void,
        *mut GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    ) -> HRESULT,
    pub PlaybackType: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AutoRepeatMode: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub PlaybackRate: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub IsShuffleActive: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionPlaybackInfo(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSessionPlaybackInfo,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSessionPlaybackInfo {
    type Vtable = IGlobalSystemMediaTransportControlsSessionPlaybackInfo_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSessionPlaybackInfo::IID;
}
impl GlobalSystemMediaTransportControlsSessionPlaybackInfo {
    pub fn Controls(&self) -> Result<GlobalSystemMediaTransportControlsSessionPlaybackControls> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Controls)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn PlaybackStatus(
        &self,
    ) -> Result<GlobalSystemMediaTransportControlsSessionPlaybackStatus> {
        unsafe {
            let mut r = GlobalSystemMediaTransportControlsSessionPlaybackStatus::default();
            (Interface::vtable(self).PlaybackStatus)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn AutoRepeatMode(&self) -> Result<IReference<MediaPlaybackAutoRepeatMode>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).AutoRepeatMode)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn PlaybackRate(&self) -> Result<IReference<f64>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).PlaybackRate)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn IsShuffleActive(&self) -> Result<IReference<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).IsShuffleActive)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IGlobalSystemMediaTransportControlsSessionTimelineProperties,
    IGlobalSystemMediaTransportControlsSessionTimelineProperties_Vtbl,
    0xede34136_6f25_588d_8ecf_ea5b6735aaa5
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionTimelineProperties_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub StartTime: unsafe extern "system" fn(*mut c_void, *mut TimeSpan) -> HRESULT,
    pub EndTime: unsafe extern "system" fn(*mut c_void, *mut TimeSpan) -> HRESULT,
    pub MinSeekTime: unsafe extern "system" fn(*mut c_void, *mut TimeSpan) -> HRESULT,
    pub MaxSeekTime: unsafe extern "system" fn(*mut c_void, *mut TimeSpan) -> HRESULT,
    pub Position: unsafe extern "system" fn(*mut c_void, *mut TimeSpan) -> HRESULT,
    pub LastUpdatedTime: unsafe extern "system" fn(*mut c_void, *mut DateTime) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionTimelineProperties(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSessionTimelineProperties,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSessionTimelineProperties {
    type Vtable = IGlobalSystemMediaTransportControlsSessionTimelineProperties_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSessionTimelineProperties::IID;
}
impl GlobalSystemMediaTransportControlsSessionTimelineProperties {
    pub fn StartTime(&self) -> Result<TimeSpan> {
        unsafe {
            let mut r = TimeSpan::default();
            (Interface::vtable(self).StartTime)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn EndTime(&self) -> Result<TimeSpan> {
        unsafe {
            let mut r = TimeSpan::default();
            (Interface::vtable(self).EndTime)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn Position(&self) -> Result<TimeSpan> {
        unsafe {
            let mut r = TimeSpan::default();
            (Interface::vtable(self).Position)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn LastUpdatedTime(&self) -> Result<DateTime> {
        unsafe {
            let mut r = DateTime::default();
            (Interface::vtable(self).LastUpdatedTime)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IGlobalSystemMediaTransportControlsSession,
    IGlobalSystemMediaTransportControlsSession_Vtbl,
    0x7148c835_9b14_5ae2_ab85_dc9b1c14e1a8
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSession_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SourceAppUserModelId: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryGetMediaPropertiesAsync:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetTimelineProperties: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetPlaybackInfo: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryPlayAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryPauseAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryStopAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryRecordAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryFastForwardAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryRewindAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TrySkipNextAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TrySkipPreviousAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryChangeChannelUpAsync:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryChangeChannelDownAsync:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryTogglePlayPauseAsync:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryChangeAutoRepeatModeAsync: unsafe extern "system" fn(
        *mut c_void,
        MediaPlaybackAutoRepeatMode,
        *mut *mut c_void,
    ) -> HRESULT,
    pub TryChangePlaybackRateAsync:
        unsafe extern "system" fn(*mut c_void, f64, *mut *mut c_void) -> HRESULT,
    pub TryChangeShuffleActiveAsync:
        unsafe extern "system" fn(*mut c_void, bool, *mut *mut c_void) -> HRESULT,
    pub TryChangePlaybackPositionAsync:
        unsafe extern "system" fn(*mut c_void, i64, *mut *mut c_void) -> HRESULT,
    pub TimelinePropertiesChanged:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveTimelinePropertiesChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub PlaybackInfoChanged:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemovePlaybackInfoChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub MediaPropertiesChanged:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveMediaPropertiesChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSession(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSession,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSession {
    type Vtable = IGlobalSystemMediaTransportControlsSession_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSession::IID;
}
impl RuntimeName for GlobalSystemMediaTransportControlsSession {
    const NAME: &'static str = "Windows.Media.Control.GlobalSystemMediaTransportControlsSession";
}
impl RuntimeType for GlobalSystemMediaTransportControlsSession {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IGlobalSystemMediaTransportControlsSession>();
}
unsafe impl Send for GlobalSystemMediaTransportControlsSession {}
unsafe impl Sync for GlobalSystemMediaTransportControlsSession {}
impl GlobalSystemMediaTransportControlsSession {
    pub fn SourceAppUserModelId(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).SourceAppUserModelId)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn TryGetMediaPropertiesAsync(
        &self,
    ) -> Result<IAsyncOperation<GlobalSystemMediaTransportControlsSessionMediaProperties>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryGetMediaPropertiesAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn GetTimelineProperties(
        &self,
    ) -> Result<GlobalSystemMediaTransportControlsSessionTimelineProperties> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetTimelineProperties)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn GetPlaybackInfo(&self) -> Result<GlobalSystemMediaTransportControlsSessionPlaybackInfo> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetPlaybackInfo)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryPlayAsync(&self) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryPlayAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryPauseAsync(&self) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryPauseAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TrySkipNextAsync(&self) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TrySkipNextAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TrySkipPreviousAsync(&self) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TrySkipPreviousAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryTogglePlayPauseAsync(&self) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryTogglePlayPauseAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryChangeAutoRepeatModeAsync(
        &self,
        mode: MediaPlaybackAutoRepeatMode,
    ) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryChangeAutoRepeatModeAsync)(
                Interface::as_raw(self),
                mode,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryChangeShuffleActiveAsync(&self, on: bool) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryChangeShuffleActiveAsync)(
                Interface::as_raw(self),
                on,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TryChangePlaybackPositionAsync(&self, pos_ticks: i64) -> Result<IAsyncOperation<bool>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryChangePlaybackPositionAsync)(
                Interface::as_raw(self),
                pos_ticks,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
    pub fn TimelinePropertiesChanged<
        P0: Param<TypedEventHandler<Self, TimelinePropertiesChangedEventArgs>>,
    >(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).TimelinePropertiesChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn RemoveTimelinePropertiesChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemoveTimelinePropertiesChanged)(
                Interface::as_raw(self),
                token,
            )
            .ok()
        }
    }
    pub fn PlaybackInfoChanged<P0: Param<TypedEventHandler<Self, PlaybackInfoChangedEventArgs>>>(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).PlaybackInfoChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn RemovePlaybackInfoChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemovePlaybackInfoChanged)(Interface::as_raw(self), token).ok()
        }
    }
    pub fn MediaPropertiesChanged<
        P0: Param<TypedEventHandler<Self, MediaPropertiesChangedEventArgs>>,
    >(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).MediaPropertiesChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn RemoveMediaPropertiesChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemoveMediaPropertiesChanged)(Interface::as_raw(self), token)
                .ok()
        }
    }
}

define_interface!(
    IGlobalSystemMediaTransportControlsSessionManager,
    IGlobalSystemMediaTransportControlsSessionManager_Vtbl,
    0xcace8eac_e86e_504a_ab31_5ff8ff1bce49
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionManager_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetCurrentSession: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetSessions: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CurrentSessionChanged:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveCurrentSessionChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub SessionsChanged: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveSessionsChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
}
define_interface!(
    IGlobalSystemMediaTransportControlsSessionManagerStatics,
    IGlobalSystemMediaTransportControlsSessionManagerStatics_Vtbl,
    0x2050c4ee_11a0_57de_aed7_c97c70338245
);
#[repr(C)]
pub struct IGlobalSystemMediaTransportControlsSessionManagerStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub RequestAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalSystemMediaTransportControlsSessionManager(IUnknown);
interface_hierarchy!(
    GlobalSystemMediaTransportControlsSessionManager,
    IUnknown,
    IInspectable
);
unsafe impl Interface for GlobalSystemMediaTransportControlsSessionManager {
    type Vtable = IGlobalSystemMediaTransportControlsSessionManager_Vtbl;
    const IID: GUID = IGlobalSystemMediaTransportControlsSessionManager::IID;
}
impl RuntimeName for GlobalSystemMediaTransportControlsSessionManager {
    const NAME: &'static str =
        "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager";
}
impl RuntimeType for GlobalSystemMediaTransportControlsSessionManager {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IGlobalSystemMediaTransportControlsSessionManager>();
}
unsafe impl Send for GlobalSystemMediaTransportControlsSessionManager {}
unsafe impl Sync for GlobalSystemMediaTransportControlsSessionManager {}
impl GlobalSystemMediaTransportControlsSessionManager {
    pub fn RequestAsync() -> Result<IAsyncOperation<Self>> {
        static SHARED: FactoryCache<
            GlobalSystemMediaTransportControlsSessionManager,
            IGlobalSystemMediaTransportControlsSessionManagerStatics,
        > = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).RequestAsync)(Interface::as_raw(this), &mut r)
                .and_then(|| Type::from_abi(r))
        })
    }
    pub fn GetCurrentSession(&self) -> Result<GlobalSystemMediaTransportControlsSession> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetCurrentSession)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn GetSessions(&self) -> Result<IVectorView<GlobalSystemMediaTransportControlsSession>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetSessions)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn CurrentSessionChanged<
        P0: Param<TypedEventHandler<Self, CurrentSessionChangedEventArgs>>,
    >(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).CurrentSessionChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn SessionsChanged<P0: Param<TypedEventHandler<Self, SessionsChangedEventArgs>>>(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).SessionsChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn RemoveCurrentSessionChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemoveCurrentSessionChanged)(Interface::as_raw(self), token)
                .ok()
        }
    }
    pub fn RemoveSessionsChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemoveSessionsChanged)(Interface::as_raw(self), token).ok()
        }
    }
}

// ============================================================================
// Windows.Devices.Geolocation
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BasicGeoposition {
    pub Latitude: f64,
    pub Longitude: f64,
    pub Altitude: f64,
}

define_interface!(
    IGeopoint,
    IGeopoint_Vtbl,
    0x6bfa00eb_e56e_49bb_9caf_cbaa78a8bcef
);
#[repr(C)]
pub struct IGeopoint_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Position: unsafe extern "system" fn(*mut c_void, *mut BasicGeoposition) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Geopoint(IUnknown);
interface_hierarchy!(Geopoint, IUnknown, IInspectable);
unsafe impl Interface for Geopoint {
    type Vtable = IGeopoint_Vtbl;
    const IID: GUID = IGeopoint::IID;
}
impl Geopoint {
    pub fn Position(&self) -> Result<BasicGeoposition> {
        unsafe {
            let mut r = BasicGeoposition::default();
            (Interface::vtable(self).Position)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IGeocoordinate,
    IGeocoordinate_Vtbl,
    0xee21a3aa_976a_4c70_803d_083ea55bcbc4
);
#[repr(C)]
pub struct IGeocoordinate_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Latitude: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub Longitude: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub Altitude: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Accuracy: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub AltitudeAccuracy: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Heading: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Speed: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Timestamp: unsafe extern "system" fn(*mut c_void, *mut DateTime) -> HRESULT,
}
define_interface!(
    IGeocoordinateWithPoint,
    IGeocoordinateWithPoint_Vtbl,
    0xfeea0525_d22c_4d46_b527_0b96066fc7db
);
#[repr(C)]
pub struct IGeocoordinateWithPoint_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Point: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Geocoordinate(IUnknown);
interface_hierarchy!(Geocoordinate, IUnknown, IInspectable);
unsafe impl Interface for Geocoordinate {
    type Vtable = IGeocoordinate_Vtbl;
    const IID: GUID = IGeocoordinate::IID;
}
impl Geocoordinate {
    pub fn Point(&self) -> Result<Geopoint> {
        let with_pt: IGeocoordinateWithPoint = Interface::cast(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&with_pt).Point)(Interface::as_raw(&with_pt), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IGeoposition,
    IGeoposition_Vtbl,
    0xc18d0454_7d41_4ff7_a957_9dffb4ef7f5b
);
#[repr(C)]
pub struct IGeoposition_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Coordinate: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CivicAddress: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Geoposition(IUnknown);
interface_hierarchy!(Geoposition, IUnknown, IInspectable);
unsafe impl Interface for Geoposition {
    type Vtable = IGeoposition_Vtbl;
    const IID: GUID = IGeoposition::IID;
}
impl RuntimeName for Geoposition {
    const NAME: &'static str = "Windows.Devices.Geolocation.Geoposition";
}
impl RuntimeType for Geoposition {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IGeoposition>();
}
impl Geoposition {
    pub fn Coordinate(&self) -> Result<Geocoordinate> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Coordinate)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IGeolocator,
    IGeolocator_Vtbl,
    0xa9c3bf62_4524_4989_8aa9_de019d2e551f
);
#[repr(C)]
pub struct IGeolocator_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub DesiredAccuracy: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub SetDesiredAccuracy: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub MovementThreshold: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub SetMovementThreshold: unsafe extern "system" fn(*mut c_void, f64) -> HRESULT,
    pub ReportInterval: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetReportInterval: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub LocationStatus: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetGeopositionAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetGeopositionAsyncWithAgeAndTimeout:
        unsafe extern "system" fn(*mut c_void, TimeSpan, TimeSpan, *mut *mut c_void) -> HRESULT,
    pub PositionChanged: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemovePositionChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub StatusChanged: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveStatusChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
}
define_interface!(
    IGeolocator2,
    IGeolocator2_Vtbl,
    0xd1b42e6d_8891_43b4_ad36_27c6fe9a97b1
);
#[repr(C)]
pub struct IGeolocator2_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub AllowFallbackToConsentlessPositions: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}
define_interface!(
    IGeolocatorWithScalarAccuracy,
    IGeolocatorWithScalarAccuracy_Vtbl,
    0x96f5d3c1_b80f_460a_994d_a96c47a51aa4
);
#[repr(C)]
pub struct IGeolocatorWithScalarAccuracy_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub DesiredAccuracyInMeters:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetDesiredAccuracyInMeters: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Geolocator(IUnknown);
interface_hierarchy!(Geolocator, IUnknown, IInspectable);
unsafe impl Interface for Geolocator {
    type Vtable = IGeolocator_Vtbl;
    const IID: GUID = IGeolocator::IID;
}
impl RuntimeName for Geolocator {
    const NAME: &'static str = "Windows.Devices.Geolocation.Geolocator";
}
impl Geolocator {
    pub fn new() -> Result<Self> {
        static SHARED: FactoryCache<Geolocator, IGenericFactory> = FactoryCache::new();
        SHARED.call(|f| f.ActivateInstance::<Self>())
    }
    pub fn AllowFallbackToConsentlessPositions(&self) -> Result<()> {
        let g2: IGeolocator2 = Interface::cast(self)?;
        unsafe {
            (Interface::vtable(&g2).AllowFallbackToConsentlessPositions)(Interface::as_raw(&g2))
                .ok()
        }
    }
    pub fn SetDesiredAccuracyInMeters(&self, value: &IReference<u32>) -> Result<()> {
        let gs: IGeolocatorWithScalarAccuracy = Interface::cast(self)?;
        unsafe {
            (Interface::vtable(&gs).SetDesiredAccuracyInMeters)(
                Interface::as_raw(&gs),
                Interface::as_raw(value),
            )
            .ok()
        }
    }
    pub fn GetGeopositionAsyncWithAgeAndTimeout(
        &self,
        maximumage: TimeSpan,
        timeout: TimeSpan,
    ) -> Result<IAsyncOperation<Geoposition>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetGeopositionAsyncWithAgeAndTimeout)(
                Interface::as_raw(self),
                maximumage,
                timeout,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IPropertyValueStatics,
    IPropertyValueStatics_Vtbl,
    0x629bdbc8_d932_4ff4_96b9_8d96c5c1e858
);
#[repr(C)]
pub struct IPropertyValueStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub CreateEmpty: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CreateUInt8: unsafe extern "system" fn(*mut c_void, u8, *mut *mut c_void) -> HRESULT,
    pub CreateInt16: unsafe extern "system" fn(*mut c_void, i16, *mut *mut c_void) -> HRESULT,
    pub CreateUInt16: unsafe extern "system" fn(*mut c_void, u16, *mut *mut c_void) -> HRESULT,
    pub CreateInt32: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT,
    pub CreateUInt32: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
struct PropertyValueMarker;
impl RuntimeName for PropertyValueMarker {
    const NAME: &'static str = "Windows.Foundation.PropertyValue";
}
pub fn box_u32(val: u32) -> Result<IInspectable> {
    static SHARED: FactoryCache<PropertyValueMarker, IPropertyValueStatics> = FactoryCache::new();
    SHARED.call(|this| unsafe {
        let mut r = ptr::null_mut();
        (Interface::vtable(this).CreateUInt32)(Interface::as_raw(this), val, &mut r)
            .and_then(|| Type::from_abi(r))
    })
}

// ============================================================================
// Windows.Devices.Radios
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RadioAccessStatus(pub i32);
impl RadioAccessStatus {
    pub const Allowed: Self = Self(1);
}
impl TypeKind for RadioAccessStatus {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for RadioAccessStatus {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Devices.Radios.RadioAccessStatus;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RadioKind(pub i32);
impl RadioKind {
    pub const Bluetooth: Self = Self(3);
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RadioState(pub i32);
impl RadioState {
    pub const On: Self = Self(1);
    pub const Off: Self = Self(2);
}

define_interface!(IRadio, IRadio_Vtbl, 0x252118df_b33e_416a_875f_1cf38ae2d83e);
#[repr(C)]
pub struct IRadio_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetStateAsync:
        unsafe extern "system" fn(*mut c_void, RadioState, *mut *mut c_void) -> HRESULT,
    pub StateChanged: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveStateChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub State: unsafe extern "system" fn(*mut c_void, *mut RadioState) -> HRESULT,
    pub Name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Kind: unsafe extern "system" fn(*mut c_void, *mut RadioKind) -> HRESULT,
}
define_interface!(
    IRadioStatics,
    IRadioStatics_Vtbl,
    0x5fb6a12e_67cb_46ae_aae9_65919f86eff4
);
#[repr(C)]
pub struct IRadioStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetRadiosAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetDeviceSelector: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub FromIdAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub RequestAccessAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Radio(IUnknown);
interface_hierarchy!(Radio, IUnknown, IInspectable);
unsafe impl Interface for Radio {
    type Vtable = IRadio_Vtbl;
    const IID: GUID = IRadio::IID;
}
impl RuntimeName for Radio {
    const NAME: &'static str = "Windows.Devices.Radios.Radio";
}
impl RuntimeType for Radio {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IRadio>();
}
unsafe impl Send for Radio {}
unsafe impl Sync for Radio {}
impl Radio {
    pub fn GetRadiosAsync() -> Result<IAsyncOperation<IVectorView<Radio>>> {
        static SHARED: FactoryCache<Radio, IRadioStatics> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).GetRadiosAsync)(Interface::as_raw(this), &mut r)
                .and_then(|| Type::from_abi(r))
        })
    }
    pub fn RequestAccessAsync() -> Result<IAsyncOperation<RadioAccessStatus>> {
        static SHARED: FactoryCache<Radio, IRadioStatics> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).RequestAccessAsync)(Interface::as_raw(this), &mut r)
                .and_then(|| Type::from_abi(r))
        })
    }
    pub fn Kind(&self) -> Result<RadioKind> {
        unsafe {
            let mut r = RadioKind::default();
            (Interface::vtable(self).Kind)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn State(&self) -> Result<RadioState> {
        unsafe {
            let mut r = RadioState::default();
            (Interface::vtable(self).State)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn SetStateAsync(&self, value: RadioState) -> Result<IAsyncOperation<RadioAccessStatus>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).SetStateAsync)(Interface::as_raw(self), value, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

// ============================================================================
// Windows.Media.Ocr, Windows.Graphics.Imaging, Windows.Storage
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BitmapPixelFormat(pub i32);
impl BitmapPixelFormat {
    pub const Bgra8: Self = Self(87);
}
impl TypeKind for BitmapPixelFormat {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for BitmapPixelFormat {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Graphics.Imaging.BitmapPixelFormat;i4)");
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BitmapBufferAccessMode(pub i32);
impl BitmapBufferAccessMode {
    pub const Read: Self = Self(0);
    pub const ReadWrite: Self = Self(1);
    pub const Write: Self = Self(2);
}
impl TypeKind for BitmapBufferAccessMode {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for BitmapBufferAccessMode {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Graphics.Imaging.BitmapBufferAccessMode;i4)");
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BitmapPlaneDescription {
    pub StartIndex: i32,
    pub Width: i32,
    pub Height: i32,
    pub Stride: i32,
}
impl TypeKind for BitmapPlaneDescription {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for BitmapPlaneDescription {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(
        b"struct(Windows.Graphics.Imaging.BitmapPlaneDescription;i4;i4;i4;i4)",
    );
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BitmapSize {
    pub Width: u32,
    pub Height: u32,
}
impl TypeKind for BitmapSize {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for BitmapSize {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"struct(Windows.Graphics.Imaging.BitmapSize;u4;u4)");
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BitmapAlphaMode(pub i32);
impl BitmapAlphaMode {
    pub const Premultiplied: Self = Self(0);
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BitmapInterpolationMode(pub i32);
impl BitmapInterpolationMode {
    pub const Fant: Self = Self(3);
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExifOrientationMode(pub i32);
impl ExifOrientationMode {
    pub const RespectExifOrientation: Self = Self(1);
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ColorManagementMode(pub i32);
impl ColorManagementMode {
    pub const DoNotColorManage: Self = Self(0);
}

define_interface!(
    IStorageFile,
    IStorageFile_Vtbl,
    0xfa3f6186_4214_428c_a64c_14c9ac7315ea
);
#[repr(C)]
pub struct IStorageFile_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub FileType: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub ContentType: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub OpenAsync:
        unsafe extern "system" fn(*mut c_void, FileAccessMode, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IStorageFileStatics,
    IStorageFileStatics_Vtbl,
    0x5984c710_daf2_43c8_8bb4_a4d3eacfd03f
);
#[repr(C)]
pub struct IStorageFileStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetFileFromPathAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageFile(IUnknown);
interface_hierarchy!(StorageFile, IUnknown, IInspectable);
unsafe impl Interface for StorageFile {
    type Vtable = IStorageFile_Vtbl;
    const IID: GUID = IStorageFile::IID;
}
impl RuntimeName for StorageFile {
    const NAME: &'static str = "Windows.Storage.StorageFile";
}
impl RuntimeType for StorageFile {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IStorageFile>();
}
impl StorageFile {
    pub fn GetFileFromPathAsync(path: &HSTRING) -> Result<IAsyncOperation<StorageFile>> {
        static SHARED: FactoryCache<StorageFile, IStorageFileStatics> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).GetFileFromPathAsync)(
                Interface::as_raw(this),
                core::mem::transmute_copy(path),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        })
    }
    pub fn OpenAsync(&self, mode: FileAccessMode) -> Result<IAsyncOperation<IRandomAccessStream>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).OpenAsync)(Interface::as_raw(self), mode, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IMemoryBuffer,
    IMemoryBuffer_Vtbl,
    0xfbc4dd2a_245b_11e4_af98_689423260cf8
);
interface_hierarchy!(IMemoryBuffer, IUnknown, IInspectable);
impl RuntimeType for IMemoryBuffer {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IMemoryBuffer_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub CreateReference: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
impl IMemoryBuffer {
    pub fn CreateReference(&self) -> Result<IMemoryBufferReference> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).CreateReference)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IMemoryBufferReference,
    IMemoryBufferReference_Vtbl,
    0xfbc4dd29_245b_11e4_af98_689423260cf8
);
interface_hierarchy!(IMemoryBufferReference, IUnknown, IInspectable);
required_hierarchy!(IMemoryBufferReference, IClosable);
impl RuntimeType for IMemoryBufferReference {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
#[repr(C)]
pub struct IMemoryBufferReference_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Capacity: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub Closed: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveClosed: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
}
impl IMemoryBufferReference {
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    IMemoryBufferByteAccess,
    IMemoryBufferByteAccess_Vtbl,
    0x5b0d3235_4dba_4d44_865e_8f1d0e4fd04d
);
interface_hierarchy!(IMemoryBufferByteAccess, IUnknown);
#[repr(C)]
pub struct IMemoryBufferByteAccess_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetBuffer: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32) -> HRESULT,
}
impl IMemoryBufferByteAccess {
    /// # Safety
    /// Returned pointer is valid only while the `IMemoryBufferReference` remains open.
    pub unsafe fn GetBuffer(&self) -> Result<(*mut u8, u32)> {
        unsafe {
            let mut ptr = ptr::null_mut();
            let mut capacity = 0u32;
            (Interface::vtable(self).GetBuffer)(Interface::as_raw(self), &mut ptr, &mut capacity)
                .map(|| (ptr, capacity))
        }
    }
}

define_interface!(
    IBitmapBuffer,
    IBitmapBuffer_Vtbl,
    0xa53e04c4_399c_438c_b28f_a63a6b83d1a1
);
#[repr(C)]
pub struct IBitmapBuffer_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetPlaneCount: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetPlaneDescription:
        unsafe extern "system" fn(*mut c_void, i32, *mut BitmapPlaneDescription) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BitmapBuffer(IUnknown);
interface_hierarchy!(BitmapBuffer, IUnknown, IInspectable);
required_hierarchy!(BitmapBuffer, IClosable, IMemoryBuffer);
unsafe impl Interface for BitmapBuffer {
    type Vtable = IBitmapBuffer_Vtbl;
    const IID: GUID = IBitmapBuffer::IID;
}
impl RuntimeName for BitmapBuffer {
    const NAME: &'static str = "Windows.Graphics.Imaging.BitmapBuffer";
}
impl RuntimeType for BitmapBuffer {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IBitmapBuffer>();
}
impl BitmapBuffer {
    pub fn GetPlaneDescription(&self, index: i32) -> Result<BitmapPlaneDescription> {
        unsafe {
            let mut r = BitmapPlaneDescription::default();
            (Interface::vtable(self).GetPlaneDescription)(Interface::as_raw(self), index, &mut r)
                .map(|| r)
        }
    }
    pub fn CreateReference(&self) -> Result<IMemoryBufferReference> {
        Interface::cast::<IMemoryBuffer>(self)?.CreateReference()
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    ISoftwareBitmap,
    ISoftwareBitmap_Vtbl,
    0x689e0708_7eef_483f_963f_da938818e073
);
#[repr(C)]
pub struct ISoftwareBitmap_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub BitmapPixelFormat:
        unsafe extern "system" fn(*mut c_void, *mut BitmapPixelFormat) -> HRESULT,
    pub BitmapAlphaMode: unsafe extern "system" fn(*mut c_void, *mut BitmapAlphaMode) -> HRESULT,
    pub PixelWidth: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub PixelHeight: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub IsReadOnly: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub SetDpiX: unsafe extern "system" fn(*mut c_void, f64) -> HRESULT,
    pub DpiX: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub SetDpiY: unsafe extern "system" fn(*mut c_void, f64) -> HRESULT,
    pub DpiY: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub LockBuffer:
        unsafe extern "system" fn(*mut c_void, BitmapBufferAccessMode, *mut *mut c_void) -> HRESULT,
    pub CopyTo: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub CopyFromBuffer: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub CopyToBuffer: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetReadOnlyView: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    ISoftwareBitmapStatics,
    ISoftwareBitmapStatics_Vtbl,
    0xdf0385db_672f_4a9d_806e_c2442f343e86
);
#[repr(C)]
pub struct ISoftwareBitmapStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Copy: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub Convert: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        BitmapPixelFormat,
        *mut *mut c_void,
    ) -> HRESULT,
    pub ConvertWithAlpha: usize,
    pub CreateCopyFromBuffer: usize,
    pub CreateCopyWithAlphaFromBuffer: usize,
    pub CreateCopyFromSurfaceAsync: usize,
    pub CreateCopyWithAlphaFromSurfaceAsync: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareBitmap(IUnknown);
interface_hierarchy!(SoftwareBitmap, IUnknown, IInspectable);
required_hierarchy!(SoftwareBitmap, IClosable);
unsafe impl Interface for SoftwareBitmap {
    type Vtable = ISoftwareBitmap_Vtbl;
    const IID: GUID = ISoftwareBitmap::IID;
}
impl RuntimeName for SoftwareBitmap {
    const NAME: &'static str = "Windows.Graphics.Imaging.SoftwareBitmap";
}
impl RuntimeType for SoftwareBitmap {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, ISoftwareBitmap>();
}
unsafe impl Send for SoftwareBitmap {}
impl SoftwareBitmap {
    pub fn BitmapPixelFormat(&self) -> Result<BitmapPixelFormat> {
        unsafe {
            let mut r = BitmapPixelFormat::default();
            (Interface::vtable(self).BitmapPixelFormat)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn PixelWidth(&self) -> Result<i32> {
        unsafe {
            let mut r = 0i32;
            (Interface::vtable(self).PixelWidth)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn PixelHeight(&self) -> Result<i32> {
        unsafe {
            let mut r = 0i32;
            (Interface::vtable(self).PixelHeight)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn LockBuffer(&self, mode: BitmapBufferAccessMode) -> Result<BitmapBuffer> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).LockBuffer)(Interface::as_raw(self), mode, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn Convert<P0: Param<SoftwareBitmap>>(
        source: P0,
        format: BitmapPixelFormat,
    ) -> Result<SoftwareBitmap> {
        static SHARED: FactoryCache<SoftwareBitmap, ISoftwareBitmapStatics> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).Convert)(
                Interface::as_raw(this),
                source.param().abi(),
                format,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        })
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    IBitmapTransform,
    IBitmapTransform_Vtbl,
    0xae755344_e268_4d35_adcf_e995d31a8d34
);
#[repr(C)]
pub struct IBitmapTransform_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub ScaledWidth: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetScaledWidth: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub ScaledHeight: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetScaledHeight: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub InterpolationMode:
        unsafe extern "system" fn(*mut c_void, *mut BitmapInterpolationMode) -> HRESULT,
    pub SetInterpolationMode:
        unsafe extern "system" fn(*mut c_void, BitmapInterpolationMode) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BitmapTransform(IUnknown);
interface_hierarchy!(BitmapTransform, IUnknown, IInspectable);
unsafe impl Interface for BitmapTransform {
    type Vtable = IBitmapTransform_Vtbl;
    const IID: GUID = IBitmapTransform::IID;
}
impl RuntimeName for BitmapTransform {
    const NAME: &'static str = "Windows.Graphics.Imaging.BitmapTransform";
}
impl BitmapTransform {
    pub fn new() -> Result<Self> {
        static SHARED: FactoryCache<BitmapTransform, IGenericFactory> = FactoryCache::new();
        SHARED.call(|f| f.ActivateInstance::<Self>())
    }
    pub fn SetScaledWidth(&self, value: u32) -> Result<()> {
        unsafe { (Interface::vtable(self).SetScaledWidth)(Interface::as_raw(self), value).ok() }
    }
    pub fn SetScaledHeight(&self, value: u32) -> Result<()> {
        unsafe { (Interface::vtable(self).SetScaledHeight)(Interface::as_raw(self), value).ok() }
    }
    pub fn SetInterpolationMode(&self, value: BitmapInterpolationMode) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetInterpolationMode)(Interface::as_raw(self), value).ok()
        }
    }
}

define_interface!(
    IBitmapFrame,
    IBitmapFrame_Vtbl,
    0x72a49a1c_8081_438d_91bc_94ecfc8185c6
);
#[repr(C)]
pub struct IBitmapFrame_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetThumbnailAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub BitmapProperties: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub BitmapPixelFormat:
        unsafe extern "system" fn(*mut c_void, *mut BitmapPixelFormat) -> HRESULT,
    pub BitmapAlphaMode: unsafe extern "system" fn(*mut c_void, *mut BitmapAlphaMode) -> HRESULT,
    pub DpiX: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub DpiY: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    pub PixelWidth: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub PixelHeight: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}
define_interface!(
    IBitmapFrameWithSoftwareBitmap,
    IBitmapFrameWithSoftwareBitmap_Vtbl,
    0xfe287c9a_420c_4963_87ad_691436e08383
);
#[repr(C)]
pub struct IBitmapFrameWithSoftwareBitmap_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetSoftwareBitmapAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetSoftwareBitmapConvertedAsync: unsafe extern "system" fn(
        *mut c_void,
        BitmapPixelFormat,
        BitmapAlphaMode,
        *mut *mut c_void,
    ) -> HRESULT,
    pub GetSoftwareBitmapTransformedAsync: unsafe extern "system" fn(
        *mut c_void,
        BitmapPixelFormat,
        BitmapAlphaMode,
        *mut c_void,
        ExifOrientationMode,
        ColorManagementMode,
        *mut *mut c_void,
    ) -> HRESULT,
}
define_interface!(
    IBitmapDecoder,
    IBitmapDecoder_Vtbl,
    0xacef22ba_1d74_4c91_9dfc_9620745233e6
);
#[repr(C)]
pub struct IBitmapDecoder_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub BitmapContainerProperties:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub DecoderInformation: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub FrameCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetPreviewAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetFrameAsync: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IBitmapDecoderStatics,
    IBitmapDecoderStatics_Vtbl,
    0x438ccb26_bcef_4e95_bad6_23a822e58d01
);
#[repr(C)]
pub struct IBitmapDecoderStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub BmpDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub JpegDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub PngDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub TiffDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub GifDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub JpegXRDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub IcoDecoderId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub GetDecoderInformationEnumerator:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CreateAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BitmapDecoder(IUnknown);
interface_hierarchy!(BitmapDecoder, IUnknown, IInspectable);
required_hierarchy!(BitmapDecoder, IBitmapFrame, IBitmapFrameWithSoftwareBitmap);
unsafe impl Interface for BitmapDecoder {
    type Vtable = IBitmapDecoder_Vtbl;
    const IID: GUID = IBitmapDecoder::IID;
}
impl RuntimeName for BitmapDecoder {
    const NAME: &'static str = "Windows.Graphics.Imaging.BitmapDecoder";
}
impl RuntimeType for BitmapDecoder {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IBitmapDecoder>();
}
impl BitmapDecoder {
    pub fn CreateAsync<P0: Param<IRandomAccessStream>>(
        stream: P0,
    ) -> Result<IAsyncOperation<BitmapDecoder>> {
        static SHARED: FactoryCache<BitmapDecoder, IBitmapDecoderStatics> = FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).CreateAsync)(
                Interface::as_raw(this),
                stream.param().abi(),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        })
    }
    pub fn PixelWidth(&self) -> Result<u32> {
        let frame: IBitmapFrame = Interface::cast(self)?;
        unsafe {
            let mut v = 0u32;
            (Interface::vtable(&frame).PixelWidth)(Interface::as_raw(&frame), &mut v).map(|| v)
        }
    }
    pub fn PixelHeight(&self) -> Result<u32> {
        let frame: IBitmapFrame = Interface::cast(self)?;
        unsafe {
            let mut v = 0u32;
            (Interface::vtable(&frame).PixelHeight)(Interface::as_raw(&frame), &mut v).map(|| v)
        }
    }
    pub fn GetSoftwareBitmapTransformedAsync<P0: Param<BitmapTransform>>(
        &self,
        pixel_format: BitmapPixelFormat,
        alpha_mode: BitmapAlphaMode,
        transform: P0,
        exif: ExifOrientationMode,
        color: ColorManagementMode,
    ) -> Result<IAsyncOperation<SoftwareBitmap>> {
        let frame: IBitmapFrameWithSoftwareBitmap = Interface::cast(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&frame).GetSoftwareBitmapTransformedAsync)(
                Interface::as_raw(&frame),
                pixel_format,
                alpha_mode,
                transform.param().abi(),
                exif,
                color,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IOcrLine,
    IOcrLine_Vtbl,
    0x0043a16f_e31f_3a24_899c_d444bd088124
);
#[repr(C)]
pub struct IOcrLine_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Words: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Text: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OcrLine(IUnknown);
interface_hierarchy!(OcrLine, IUnknown, IInspectable);
unsafe impl Interface for OcrLine {
    type Vtable = IOcrLine_Vtbl;
    const IID: GUID = IOcrLine::IID;
}
impl RuntimeName for OcrLine {
    const NAME: &'static str = "Windows.Media.Ocr.OcrLine";
}
impl RuntimeType for OcrLine {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IOcrLine>();
}
impl OcrLine {
    pub fn Text(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Text)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
}

define_interface!(
    IOcrResult,
    IOcrResult_Vtbl,
    0x9bd235b2_175b_3d6a_92e2_388c206e2f63
);
#[repr(C)]
pub struct IOcrResult_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Lines: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub TextAngle: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Text: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OcrResult(IUnknown);
interface_hierarchy!(OcrResult, IUnknown, IInspectable);
unsafe impl Interface for OcrResult {
    type Vtable = IOcrResult_Vtbl;
    const IID: GUID = IOcrResult::IID;
}
impl RuntimeName for OcrResult {
    const NAME: &'static str = "Windows.Media.Ocr.OcrResult";
}
impl RuntimeType for OcrResult {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IOcrResult>();
}
impl OcrResult {
    pub fn Lines(&self) -> Result<IVectorView<OcrLine>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Lines)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IOcrEngine,
    IOcrEngine_Vtbl,
    0x5a14bc41_5b76_3140_b680_8825562683ac
);
#[repr(C)]
pub struct IOcrEngine_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub RecognizeAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub RecognizerLanguage: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IOcrEngineStatics,
    IOcrEngineStatics_Vtbl,
    0x5bffa85a_3384_3540_9940_699120d428a8
);
#[repr(C)]
pub struct IOcrEngineStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub MaxImageDimension: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub AvailableRecognizerLanguages:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub IsLanguageSupported:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut bool) -> HRESULT,
    pub TryCreateFromLanguage:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub TryCreateFromUserProfileLanguages:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OcrEngine(IUnknown);
interface_hierarchy!(OcrEngine, IUnknown, IInspectable);
unsafe impl Interface for OcrEngine {
    type Vtable = IOcrEngine_Vtbl;
    const IID: GUID = IOcrEngine::IID;
}
impl RuntimeName for OcrEngine {
    const NAME: &'static str = "Windows.Media.Ocr.OcrEngine";
}
impl OcrEngine {
    fn statics<R>(f: impl FnOnce(&IOcrEngineStatics) -> Result<R>) -> Result<R> {
        static SHARED: FactoryCache<OcrEngine, IOcrEngineStatics> = FactoryCache::new();
        SHARED.call(f)
    }
    pub fn MaxImageDimension() -> Result<u32> {
        Self::statics(|this| unsafe {
            let mut r = 0u32;
            (Interface::vtable(this).MaxImageDimension)(Interface::as_raw(this), &mut r).map(|| r)
        })
    }
    pub fn AvailableRecognizerLanguagesCount() -> Result<u32> {
        Self::statics(|this| unsafe {
            let mut raw = ptr::null_mut();
            (Interface::vtable(this).AvailableRecognizerLanguages)(
                Interface::as_raw(this),
                &mut raw,
            )
            .and_then(|| {
                let view: IVectorView<IInspectable> = Type::from_abi(raw)?;
                view.Size()
            })
        })
    }
    pub fn TryCreateFromUserProfileLanguages() -> Result<OcrEngine> {
        Self::statics(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).TryCreateFromUserProfileLanguages)(
                Interface::as_raw(this),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        })
    }
    pub fn RecognizeAsync<P0: Param<SoftwareBitmap>>(
        &self,
        bitmap: P0,
    ) -> Result<IAsyncOperation<OcrResult>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).RecognizeAsync)(
                Interface::as_raw(self),
                bitmap.param().abi(),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
}

// ============================================================================
// Windows.UI.Notifications & Management & Windows.ApplicationModel
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UserNotificationListenerAccessStatus(pub i32);
impl UserNotificationListenerAccessStatus {
    pub const Allowed: Self = Self(1);
    pub const Denied: Self = Self(2);
}
impl TypeKind for UserNotificationListenerAccessStatus {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for UserNotificationListenerAccessStatus {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(
        b"enum(Windows.UI.Notifications.Management.UserNotificationListenerAccessStatus;i4)",
    );
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NotificationKinds(pub u32);
impl NotificationKinds {
    pub const Toast: Self = Self(1);
}

define_interface!(
    IAdaptiveNotificationText,
    IAdaptiveNotificationText_Vtbl,
    0x46d4a3be_609a_4326_a40b_bfde872034a3
);
#[repr(C)]
pub struct IAdaptiveNotificationText_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Text: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdaptiveNotificationText(IUnknown);
interface_hierarchy!(AdaptiveNotificationText, IUnknown, IInspectable);
unsafe impl Interface for AdaptiveNotificationText {
    type Vtable = IAdaptiveNotificationText_Vtbl;
    const IID: GUID = IAdaptiveNotificationText::IID;
}
impl RuntimeName for AdaptiveNotificationText {
    const NAME: &'static str = "Windows.UI.Notifications.AdaptiveNotificationText";
}
impl RuntimeType for AdaptiveNotificationText {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IAdaptiveNotificationText>();
}
impl AdaptiveNotificationText {
    pub fn Text(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Text)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
}

define_interface!(
    INotificationBinding,
    INotificationBinding_Vtbl,
    0xf29e4b85_0370_4ad3_b4ea_da9e35e7eabf
);
#[repr(C)]
pub struct INotificationBinding_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Template: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetTemplate: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Language: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetLanguage: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Hints: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetTextElements: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationBinding(IUnknown);
interface_hierarchy!(NotificationBinding, IUnknown, IInspectable);
unsafe impl Interface for NotificationBinding {
    type Vtable = INotificationBinding_Vtbl;
    const IID: GUID = INotificationBinding::IID;
}
impl NotificationBinding {
    pub fn GetTextElements(&self) -> Result<IVectorView<AdaptiveNotificationText>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetTextElements)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IKnownNotificationBindingsStatics,
    IKnownNotificationBindingsStatics_Vtbl,
    0x79427bae_a8b7_4d58_89ea_76a7b7bccded
);
#[repr(C)]
pub struct IKnownNotificationBindingsStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub ToastGeneric: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
pub struct KnownNotificationBindings;
impl RuntimeName for KnownNotificationBindings {
    const NAME: &'static str = "Windows.UI.Notifications.KnownNotificationBindings";
}
impl KnownNotificationBindings {
    pub fn ToastGeneric() -> Result<HSTRING> {
        static SHARED: FactoryCache<KnownNotificationBindings, IKnownNotificationBindingsStatics> =
            FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).ToastGeneric)(Interface::as_raw(this), &mut r)
                .map(|| core::mem::transmute(r))
        })
    }
}

define_interface!(
    INotificationVisual,
    INotificationVisual_Vtbl,
    0x68835b8e_aa56_4e11_86d3_5f9a6957bc5b
);
#[repr(C)]
pub struct INotificationVisual_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Language: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetLanguage: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Bindings: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetBinding:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationVisual(IUnknown);
interface_hierarchy!(NotificationVisual, IUnknown, IInspectable);
unsafe impl Interface for NotificationVisual {
    type Vtable = INotificationVisual_Vtbl;
    const IID: GUID = INotificationVisual::IID;
}
impl NotificationVisual {
    pub fn GetBinding(&self, template_name: &HSTRING) -> Result<NotificationBinding> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetBinding)(
                Interface::as_raw(self),
                core::mem::transmute_copy(template_name),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    INotification,
    INotification_Vtbl,
    0x108037fe_eb76_4f82_97bc_da07530a2e20
);
#[repr(C)]
pub struct INotification_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub ExpirationTime: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetExpirationTime: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Visual: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Notification(IUnknown);
interface_hierarchy!(Notification, IUnknown, IInspectable);
unsafe impl Interface for Notification {
    type Vtable = INotification_Vtbl;
    const IID: GUID = INotification::IID;
}
impl Notification {
    pub fn Visual(&self) -> Result<NotificationVisual> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Visual)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IAppDisplayInfo,
    IAppDisplayInfo_Vtbl,
    0x1aeb1103_e4d4_41aa_a4f6_c4a276e79eac
);
#[repr(C)]
pub struct IAppDisplayInfo_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub DisplayName: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Description: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetLogo: unsafe extern "system" fn(*mut c_void, Size, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppDisplayInfo(IUnknown);
interface_hierarchy!(AppDisplayInfo, IUnknown, IInspectable);
unsafe impl Interface for AppDisplayInfo {
    type Vtable = IAppDisplayInfo_Vtbl;
    const IID: GUID = IAppDisplayInfo::IID;
}
impl AppDisplayInfo {
    pub fn DisplayName(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).DisplayName)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn GetLogo(&self, size: Size) -> Result<IRandomAccessStreamReference> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetLogo)(Interface::as_raw(self), size, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IAppInfo,
    IAppInfo_Vtbl,
    0xcf7f59b3_6a09_4de8_a6c0_5792d56880d1
);
#[repr(C)]
pub struct IAppInfo_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Id: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AppUserModelId: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub DisplayInfo: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppInfo(IUnknown);
interface_hierarchy!(AppInfo, IUnknown, IInspectable);
unsafe impl Interface for AppInfo {
    type Vtable = IAppInfo_Vtbl;
    const IID: GUID = IAppInfo::IID;
}
impl AppInfo {
    pub fn AppUserModelId(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).AppUserModelId)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn DisplayInfo(&self) -> Result<AppDisplayInfo> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).DisplayInfo)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IUserNotification,
    IUserNotification_Vtbl,
    0xadf7e52f_4e53_42d5_9c33_eb5ea515b23e
);
#[repr(C)]
pub struct IUserNotification_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Notification: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub AppInfo: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Id: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub CreationTime: unsafe extern "system" fn(*mut c_void, *mut DateTime) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserNotification(IUnknown);
interface_hierarchy!(UserNotification, IUnknown, IInspectable);
unsafe impl Interface for UserNotification {
    type Vtable = IUserNotification_Vtbl;
    const IID: GUID = IUserNotification::IID;
}
impl RuntimeName for UserNotification {
    const NAME: &'static str = "Windows.UI.Notifications.UserNotification";
}
impl RuntimeType for UserNotification {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IUserNotification>();
}
impl UserNotification {
    pub fn Notification(&self) -> Result<Notification> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Notification)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn AppInfo(&self) -> Result<AppInfo> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).AppInfo)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn Id(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Id)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn CreationTime(&self) -> Result<DateTime> {
        unsafe {
            let mut r = DateTime::default();
            (Interface::vtable(self).CreationTime)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IUserNotificationChangedEventArgs,
    IUserNotificationChangedEventArgs_Vtbl,
    0xb6bd6839_79cf_4b25_82c0_0ce1eef81f8c
);
#[repr(C)]
pub struct IUserNotificationChangedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserNotificationChangedEventArgs(IUnknown);
interface_hierarchy!(UserNotificationChangedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for UserNotificationChangedEventArgs {
    type Vtable = IUserNotificationChangedEventArgs_Vtbl;
    const IID: GUID = IUserNotificationChangedEventArgs::IID;
}
impl RuntimeName for UserNotificationChangedEventArgs {
    const NAME: &'static str = "Windows.UI.Notifications.UserNotificationChangedEventArgs";
}
impl RuntimeType for UserNotificationChangedEventArgs {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IUserNotificationChangedEventArgs>();
}

define_interface!(
    IUserNotificationListener,
    IUserNotificationListener_Vtbl,
    0x62553e41_8a06_4cef_8215_6033a5be4b03
);
#[repr(C)]
pub struct IUserNotificationListener_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub RequestAccessAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetAccessStatus: unsafe extern "system" fn(
        *mut c_void,
        *mut UserNotificationListenerAccessStatus,
    ) -> HRESULT,
    pub NotificationChanged:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveNotificationChanged: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub GetNotificationsAsync:
        unsafe extern "system" fn(*mut c_void, NotificationKinds, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IUserNotificationListenerStatics,
    IUserNotificationListenerStatics_Vtbl,
    0xff6123cf_4386_4aa3_b73d_b804e5b63b23
);
#[repr(C)]
pub struct IUserNotificationListenerStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Current: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserNotificationListener(IUnknown);
interface_hierarchy!(UserNotificationListener, IUnknown, IInspectable);
unsafe impl Interface for UserNotificationListener {
    type Vtable = IUserNotificationListener_Vtbl;
    const IID: GUID = IUserNotificationListener::IID;
}
impl RuntimeName for UserNotificationListener {
    const NAME: &'static str = "Windows.UI.Notifications.Management.UserNotificationListener";
}
impl RuntimeType for UserNotificationListener {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IUserNotificationListener>();
}
unsafe impl Send for UserNotificationListener {}
unsafe impl Sync for UserNotificationListener {}
impl UserNotificationListener {
    pub fn Current() -> Result<Self> {
        static SHARED: FactoryCache<UserNotificationListener, IUserNotificationListenerStatics> =
            FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).Current)(Interface::as_raw(this), &mut r)
                .and_then(|| Type::from_abi(r))
        })
    }
    pub fn RequestAccessAsync(
        &self,
    ) -> Result<IAsyncOperation<UserNotificationListenerAccessStatus>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).RequestAccessAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn GetAccessStatus(&self) -> Result<UserNotificationListenerAccessStatus> {
        unsafe {
            let mut r = UserNotificationListenerAccessStatus::default();
            (Interface::vtable(self).GetAccessStatus)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn NotificationChanged<
        P0: Param<TypedEventHandler<Self, UserNotificationChangedEventArgs>>,
    >(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut r = 0i64;
            (Interface::vtable(self).NotificationChanged)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut r,
            )
            .map(|| r)
        }
    }
    pub fn RemoveNotificationChanged(&self, token: i64) -> Result<()> {
        unsafe {
            (Interface::vtable(self).RemoveNotificationChanged)(Interface::as_raw(self), token).ok()
        }
    }
    pub fn GetNotificationsAsync(
        &self,
        kinds: NotificationKinds,
    ) -> Result<IAsyncOperation<IVectorView<UserNotification>>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetNotificationsAsync)(Interface::as_raw(self), kinds, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

// ============================================================================
// Windows.Networking.Connectivity
// ============================================================================

define_interface!(
    INetworkAdapter,
    INetworkAdapter_Vtbl,
    0x3b542e03_5388_496c_a8a3_affd39aec2e6
);
#[repr(C)]
pub struct INetworkAdapter_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub OutboundMaxBitsPerSecond: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    pub InboundMaxBitsPerSecond: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    pub IanaInterfaceType: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub NetworkItem: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub NetworkAdapterId: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkAdapter(IUnknown);
interface_hierarchy!(NetworkAdapter, IUnknown, IInspectable);
unsafe impl Interface for NetworkAdapter {
    type Vtable = INetworkAdapter_Vtbl;
    const IID: GUID = INetworkAdapter::IID;
}
impl NetworkAdapter {
    pub fn InboundMaxBitsPerSecond(&self) -> Result<u64> {
        unsafe {
            let mut r = 0u64;
            (Interface::vtable(self).InboundMaxBitsPerSecond)(Interface::as_raw(self), &mut r)
                .map(|| r)
        }
    }
    pub fn NetworkAdapterId(&self) -> Result<GUID> {
        unsafe {
            let mut r = GUID::zeroed();
            (Interface::vtable(self).NetworkAdapterId)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IWlanConnectionProfileDetails,
    IWlanConnectionProfileDetails_Vtbl,
    0x562098cb_b35a_4bf1_a884_b7557e88ff86
);
#[repr(C)]
pub struct IWlanConnectionProfileDetails_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetConnectedSsid: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WlanConnectionProfileDetails(IUnknown);
interface_hierarchy!(WlanConnectionProfileDetails, IUnknown, IInspectable);
unsafe impl Interface for WlanConnectionProfileDetails {
    type Vtable = IWlanConnectionProfileDetails_Vtbl;
    const IID: GUID = IWlanConnectionProfileDetails::IID;
}
impl WlanConnectionProfileDetails {
    pub fn GetConnectedSsid(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).GetConnectedSsid)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
}

define_interface!(
    IConnectionProfile,
    IConnectionProfile_Vtbl,
    0x71ba143c_598e_49d0_84eb_8febaedcc195
);
#[repr(C)]
pub struct IConnectionProfile_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub ProfileName: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetNetworkConnectivityLevel: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetNetworkNames: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetConnectionCost: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetDataPlanStatus: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub NetworkAdapter: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IConnectionProfile2,
    IConnectionProfile2_Vtbl,
    0xe2045145_4c9f_400c_9150_7ec7d6e2888a
);
#[repr(C)]
pub struct IConnectionProfile2_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub IsWwanConnectionProfile: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsWlanConnectionProfile: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub WwanConnectionProfileDetails:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub WlanConnectionProfileDetails:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub ServiceProviderGuid: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetSignalBars: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionProfile(IUnknown);
interface_hierarchy!(ConnectionProfile, IUnknown, IInspectable);
unsafe impl Interface for ConnectionProfile {
    type Vtable = IConnectionProfile_Vtbl;
    const IID: GUID = IConnectionProfile::IID;
}
impl ConnectionProfile {
    pub fn NetworkAdapter(&self) -> Result<NetworkAdapter> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).NetworkAdapter)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn IsWlanConnectionProfile(&self) -> Result<bool> {
        let p2: IConnectionProfile2 = Interface::cast(self)?;
        unsafe {
            let mut r = false;
            (Interface::vtable(&p2).IsWlanConnectionProfile)(Interface::as_raw(&p2), &mut r)
                .map(|| r)
        }
    }
    pub fn WlanConnectionProfileDetails(&self) -> Result<WlanConnectionProfileDetails> {
        let p2: IConnectionProfile2 = Interface::cast(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&p2).WlanConnectionProfileDetails)(Interface::as_raw(&p2), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn GetSignalBars(&self) -> Result<IReference<u8>> {
        let p2: IConnectionProfile2 = Interface::cast(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&p2).GetSignalBars)(Interface::as_raw(&p2), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    INetworkInformationStatics,
    INetworkInformationStatics_Vtbl,
    0x5074f851_950d_4165_9c15_365619481eea
);
#[repr(C)]
pub struct INetworkInformationStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub GetConnectionProfiles: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetInternetConnectionProfile:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
pub struct NetworkInformation;
impl RuntimeName for NetworkInformation {
    const NAME: &'static str = "Windows.Networking.Connectivity.NetworkInformation";
}
impl NetworkInformation {
    pub fn GetInternetConnectionProfile() -> Result<ConnectionProfile> {
        static SHARED: FactoryCache<NetworkInformation, INetworkInformationStatics> =
            FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).GetInternetConnectionProfile)(Interface::as_raw(this), &mut r)
                .and_then(|| Type::from_abi(r))
        })
    }
}

// ============================================================================
// Windows.Foundation.Collections, Devices.Enumeration, Media.Capture
// ============================================================================

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IIterator<T: RuntimeType + 'static>(IUnknown, PhantomData<T>);
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown> for IIterator<T> {}
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable> for IIterator<T> {}
unsafe impl<T: RuntimeType + 'static> Interface for IIterator<T> {
    type Vtable = IIterator_Vtbl<T>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<T: RuntimeType + 'static> RuntimeType for IIterator<T> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({6a79e863-4300-459a-9966-cbb660963ee1}")
        .push_slice(b";")
        .push_other(T::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IIterator_Vtbl<T: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub Current: unsafe extern "system" fn(*mut c_void, *mut AbiType<T>) -> HRESULT,
    pub HasCurrent: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub MoveNext: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub GetMany: unsafe extern "system" fn(*mut c_void, u32, *mut AbiType<T>, *mut u32) -> HRESULT,
    pub T: PhantomData<T>,
}
impl<T: RuntimeType + 'static> IIterator<T> {
    pub fn Current(&self) -> Result<T> {
        unsafe {
            let mut result__: AbiType<T> = core::mem::zeroed();
            (Interface::vtable(self).Current)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
    pub fn HasCurrent(&self) -> Result<bool> {
        unsafe {
            let mut result__ = false;
            (Interface::vtable(self).HasCurrent)(Interface::as_raw(self), &mut result__)
                .map(|| result__)
        }
    }
    pub fn MoveNext(&self) -> Result<bool> {
        unsafe {
            let mut result__ = false;
            (Interface::vtable(self).MoveNext)(Interface::as_raw(self), &mut result__)
                .map(|| result__)
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IIterable<T: RuntimeType + 'static>(IUnknown, PhantomData<T>);
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown> for IIterable<T> {}
impl<T: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable> for IIterable<T> {}
unsafe impl<T: RuntimeType + 'static> Interface for IIterable<T> {
    type Vtable = IIterable_Vtbl<T>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<T: RuntimeType + 'static> RuntimeType for IIterable<T> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({faa585ea-6214-4217-afda-7f46de5869b3}")
        .push_slice(b";")
        .push_other(T::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IIterable_Vtbl<T: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub First: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub T: PhantomData<T>,
}
impl<T: RuntimeType + 'static> IIterable<T> {
    pub fn First(&self) -> Result<IIterator<T>> {
        unsafe {
            let mut result__ = ptr::null_mut();
            (Interface::vtable(self).First)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IKeyValuePair<K: RuntimeType + 'static, V: RuntimeType + 'static>(
    IUnknown,
    PhantomData<K>,
    PhantomData<V>,
);
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown>
    for IKeyValuePair<K, V>
{
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable>
    for IKeyValuePair<K, V>
{
}
unsafe impl<K: RuntimeType + 'static, V: RuntimeType + 'static> Interface for IKeyValuePair<K, V> {
    type Vtable = IKeyValuePair_Vtbl<K, V>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> RuntimeType for IKeyValuePair<K, V> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({02b51929-c1c4-4a7e-8940-0312b5c18500}")
        .push_slice(b";")
        .push_other(K::SIGNATURE)
        .push_slice(b";")
        .push_other(V::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IKeyValuePair_Vtbl<K: RuntimeType + 'static, V: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub Key: unsafe extern "system" fn(*mut c_void, *mut AbiType<K>) -> HRESULT,
    pub Value: unsafe extern "system" fn(*mut c_void, *mut AbiType<V>) -> HRESULT,
    pub K: PhantomData<K>,
    pub V: PhantomData<V>,
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> IKeyValuePair<K, V> {
    pub fn Value(&self) -> Result<V> {
        unsafe {
            let mut result__: AbiType<V> = core::mem::zeroed();
            (Interface::vtable(self).Value)(Interface::as_raw(self), &mut result__)
                .and_then(|| Type::from_abi(result__))
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IMapView<K: RuntimeType + 'static, V: RuntimeType + 'static>(
    IUnknown,
    PhantomData<K>,
    PhantomData<V>,
);
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> windows_core::imp::CanInto<IUnknown>
    for IMapView<K, V>
{
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> windows_core::imp::CanInto<IInspectable>
    for IMapView<K, V>
{
}
unsafe impl<K: RuntimeType + 'static, V: RuntimeType + 'static> Interface for IMapView<K, V> {
    type Vtable = IMapView_Vtbl<K, V>;
    const IID: GUID = GUID::from_signature(<Self as RuntimeType>::SIGNATURE);
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> RuntimeType for IMapView<K, V> {
    const SIGNATURE: ConstBuffer = ConstBuffer::new()
        .push_slice(b"pinterface({e480ce40-a338-4ada-adcf-272272e48cb9}")
        .push_slice(b";")
        .push_other(K::SIGNATURE)
        .push_slice(b";")
        .push_other(V::SIGNATURE)
        .push_slice(b")");
}
#[repr(C)]
pub struct IMapView_Vtbl<K: RuntimeType + 'static, V: RuntimeType + 'static> {
    pub base__: IInspectable_Vtbl,
    pub Lookup: unsafe extern "system" fn(*mut c_void, AbiType<K>, *mut AbiType<V>) -> HRESULT,
    pub Size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub HasKey: unsafe extern "system" fn(*mut c_void, AbiType<K>, *mut bool) -> HRESULT,
    pub Split: unsafe extern "system" fn(*mut c_void, *mut *mut c_void, *mut *mut c_void) -> HRESULT,
    pub K: PhantomData<K>,
    pub V: PhantomData<V>,
}
impl<K: RuntimeType + 'static, V: RuntimeType + 'static> IMapView<K, V> {
    pub fn First(&self) -> Result<IIterator<IKeyValuePair<K, V>>> {
        Interface::cast::<IIterable<IKeyValuePair<K, V>>>(self)?.First()
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeviceClass(pub i32);
impl DeviceClass {
    pub const All: Self = Self(0);
    pub const VideoCapture: Self = Self(4);
}
impl TypeKind for DeviceClass {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for DeviceClass {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Devices.Enumeration.DeviceClass;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Panel(pub i32);
impl Panel {
    pub const Unknown: Self = Self(0);
    pub const Front: Self = Self(1);
    pub const Back: Self = Self(2);
}
impl TypeKind for Panel {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for Panel {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Devices.Enumeration.Panel;i4)");
}

define_interface!(
    IEnclosureLocation,
    IEnclosureLocation_Vtbl,
    0x42340a27_5810_459c_aabb_c65e1f813ecf
);
#[repr(C)]
pub struct IEnclosureLocation_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub InDock: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub InLid: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub Panel: unsafe extern "system" fn(*mut c_void, *mut Panel) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnclosureLocation(IUnknown);
interface_hierarchy!(EnclosureLocation, IUnknown, IInspectable);
unsafe impl Interface for EnclosureLocation {
    type Vtable = IEnclosureLocation_Vtbl;
    const IID: GUID = IEnclosureLocation::IID;
}
impl RuntimeName for EnclosureLocation {
    const NAME: &'static str = "Windows.Devices.Enumeration.EnclosureLocation";
}
impl RuntimeType for EnclosureLocation {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IEnclosureLocation>();
}
impl EnclosureLocation {
    pub fn Panel(&self) -> Result<Panel> {
        unsafe {
            let mut r = Panel::default();
            (Interface::vtable(self).Panel)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IDeviceInformation,
    IDeviceInformation_Vtbl,
    0xaba0fb95_4398_489d_8e44_e6130927011f
);
#[repr(C)]
pub struct IDeviceInformation_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Id: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub IsEnabled: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub IsDefault: unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT,
    pub EnclosureLocation: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Properties: usize,
    pub Update: usize,
    pub GetThumbnailAsync: usize,
    pub GetGlyphThumbnailAsync: usize,
}
define_interface!(
    IDeviceInformationStatics,
    IDeviceInformationStatics_Vtbl,
    0xc17f100e_3a46_4a78_8013_769dc9b97390
);
#[repr(C)]
pub struct IDeviceInformationStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub CreateFromIdAsync: usize,
    pub CreateFromIdAsyncAdditionalProperties: usize,
    pub FindAllAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub FindAllAsyncDeviceClass:
        unsafe extern "system" fn(*mut c_void, DeviceClass, *mut *mut c_void) -> HRESULT,
    pub FindAllAsyncAqsFilter: usize,
    pub FindAllAsyncAqsFilterAndAdditionalProperties: usize,
    pub CreateWatcher: usize,
    pub CreateWatcherDeviceClass: usize,
    pub CreateWatcherAqsFilter: usize,
    pub CreateWatcherAqsFilterAndAdditionalProperties: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceInformation(IUnknown);
interface_hierarchy!(DeviceInformation, IUnknown, IInspectable);
unsafe impl Interface for DeviceInformation {
    type Vtable = IDeviceInformation_Vtbl;
    const IID: GUID = IDeviceInformation::IID;
}
impl RuntimeName for DeviceInformation {
    const NAME: &'static str = "Windows.Devices.Enumeration.DeviceInformation";
}
impl RuntimeType for DeviceInformation {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IDeviceInformation>();
}
unsafe impl Send for DeviceInformation {}
unsafe impl Sync for DeviceInformation {}
impl DeviceInformation {
    pub fn FindAllAsyncDeviceClass(
        device_class: DeviceClass,
    ) -> Result<IAsyncOperation<DeviceInformationCollection>> {
        static SHARED: FactoryCache<DeviceInformation, IDeviceInformationStatics> =
            FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).FindAllAsyncDeviceClass)(
                Interface::as_raw(this),
                device_class,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        })
    }
    pub fn Id(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Id)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn Name(&self) -> Result<HSTRING> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Name)(Interface::as_raw(self), &mut r)
                .map(|| core::mem::transmute(r))
        }
    }
    pub fn IsEnabled(&self) -> Result<bool> {
        unsafe {
            let mut r = false;
            (Interface::vtable(self).IsEnabled)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn EnclosureLocation(&self) -> Result<EnclosureLocation> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).EnclosureLocation)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceInformationCollection(IUnknown);
interface_hierarchy!(
    DeviceInformationCollection,
    IUnknown,
    IInspectable,
    IVectorView<DeviceInformation>
);
unsafe impl Interface for DeviceInformationCollection {
    type Vtable = <IVectorView<DeviceInformation> as Interface>::Vtable;
    const IID: GUID = <IVectorView<DeviceInformation> as Interface>::IID;
}
impl RuntimeName for DeviceInformationCollection {
    const NAME: &'static str = "Windows.Devices.Enumeration.DeviceInformationCollection";
}
impl RuntimeType for DeviceInformationCollection {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IVectorView<DeviceInformation>>();
}
unsafe impl Send for DeviceInformationCollection {}
unsafe impl Sync for DeviceInformationCollection {}
impl DeviceInformationCollection {
    pub fn Size(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Size)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn GetAt(&self, index: u32) -> Result<DeviceInformation> {
        unsafe {
            let mut r = core::mem::zeroed();
            (Interface::vtable(self).GetAt)(Interface::as_raw(self), index, &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IMediaRatio,
    IMediaRatio_Vtbl,
    0xd2d0fee5_8929_401d_ac78_7d357e378163
);
#[repr(C)]
pub struct IMediaRatio_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetNumerator: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub Numerator: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetDenominator: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub Denominator: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaRatio(IUnknown);
interface_hierarchy!(MediaRatio, IUnknown, IInspectable);
unsafe impl Interface for MediaRatio {
    type Vtable = IMediaRatio_Vtbl;
    const IID: GUID = IMediaRatio::IID;
}
impl RuntimeName for MediaRatio {
    const NAME: &'static str = "Windows.Media.MediaProperties.MediaRatio";
}
impl RuntimeType for MediaRatio {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaRatio>();
}
impl MediaRatio {
    pub fn Numerator(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Numerator)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn Denominator(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Denominator)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IMediaEncodingSubtypesStatics,
    IMediaEncodingSubtypesStatics_Vtbl,
    0x37b6580e_a171_4464_ba5a_53189e48c1c8
);
#[repr(C)]
pub struct IMediaEncodingSubtypesStatics_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Aac: usize,
    pub AacAdts: usize,
    pub Ac3: usize,
    pub AmrNb: usize,
    pub AmrWb: usize,
    pub Argb32: usize,
    pub Asf: usize,
    pub Avi: usize,
    pub Bgra8: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
pub struct MediaEncodingSubtypes;
impl RuntimeName for MediaEncodingSubtypes {
    const NAME: &'static str = "Windows.Media.MediaProperties.MediaEncodingSubtypes";
}
impl MediaEncodingSubtypes {
    pub fn Bgra8() -> Result<HSTRING> {
        static SHARED: FactoryCache<MediaEncodingSubtypes, IMediaEncodingSubtypesStatics> =
            FactoryCache::new();
        SHARED.call(|this| unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(this).Bgra8)(Interface::as_raw(this), &mut r)
                .map(|| core::mem::transmute(r))
        })
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaCaptureSharingMode(pub i32);
impl MediaCaptureSharingMode {
    pub const ExclusiveControl: Self = Self(0);
    pub const SharedReadOnly: Self = Self(1);
}
impl TypeKind for MediaCaptureSharingMode {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaCaptureSharingMode {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.Capture.MediaCaptureSharingMode;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaCaptureMemoryPreference(pub i32);
impl MediaCaptureMemoryPreference {
    pub const Auto: Self = Self(0);
    pub const Cpu: Self = Self(1);
}
impl TypeKind for MediaCaptureMemoryPreference {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaCaptureMemoryPreference {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.Capture.MediaCaptureMemoryPreference;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StreamingCaptureMode(pub i32);
impl StreamingCaptureMode {
    pub const AudioAndVideo: Self = Self(0);
    pub const Audio: Self = Self(1);
    pub const Video: Self = Self(2);
}
impl TypeKind for StreamingCaptureMode {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for StreamingCaptureMode {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.Capture.StreamingCaptureMode;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaStreamType(pub i32);
impl MediaStreamType {
    pub const VideoPreview: Self = Self(0);
    pub const VideoRecord: Self = Self(1);
    pub const Audio: Self = Self(2);
    pub const Photo: Self = Self(3);
    pub const Metadata: Self = Self(4);
}
impl TypeKind for MediaStreamType {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaStreamType {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.Capture.MediaStreamType;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaFrameSourceKind(pub i32);
impl MediaFrameSourceKind {
    pub const Custom: Self = Self(0);
    pub const Color: Self = Self(1);
}
impl TypeKind for MediaFrameSourceKind {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaFrameSourceKind {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::from_slice(b"enum(Windows.Media.Capture.Frames.MediaFrameSourceKind;i4)");
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaFrameReaderAcquisitionMode(pub i32);
impl MediaFrameReaderAcquisitionMode {
    pub const Realtime: Self = Self(0);
    pub const Buffered: Self = Self(1);
}
impl TypeKind for MediaFrameReaderAcquisitionMode {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaFrameReaderAcquisitionMode {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(
        b"enum(Windows.Media.Capture.Frames.MediaFrameReaderAcquisitionMode;i4)",
    );
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaFrameReaderStartStatus(pub i32);
impl MediaFrameReaderStartStatus {
    pub const Success: Self = Self(0);
    pub const UnknownFailure: Self = Self(1);
    pub const DeviceNotAvailable: Self = Self(2);
    pub const OutputFormatNotSupported: Self = Self(3);
    pub const ExclusiveControlNotAvailable: Self = Self(4);
}
impl TypeKind for MediaFrameReaderStartStatus {
    type TypeKind = windows_core::CopyType;
}
impl RuntimeType for MediaFrameReaderStartStatus {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(
        b"enum(Windows.Media.Capture.Frames.MediaFrameReaderStartStatus;i4)",
    );
}

define_interface!(
    IVideoMediaFrameFormat,
    IVideoMediaFrameFormat_Vtbl,
    0x46027fc0_d71b_45c7_8f14_6d9a0ae604e4
);
#[repr(C)]
pub struct IVideoMediaFrameFormat_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub MediaFrameFormat: usize,
    pub DepthFormat: usize,
    pub Width: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub Height: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoMediaFrameFormat(IUnknown);
interface_hierarchy!(VideoMediaFrameFormat, IUnknown, IInspectable);
unsafe impl Interface for VideoMediaFrameFormat {
    type Vtable = IVideoMediaFrameFormat_Vtbl;
    const IID: GUID = IVideoMediaFrameFormat::IID;
}
impl RuntimeName for VideoMediaFrameFormat {
    const NAME: &'static str = "Windows.Media.Capture.Frames.VideoMediaFrameFormat";
}
impl RuntimeType for VideoMediaFrameFormat {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IVideoMediaFrameFormat>();
}
impl VideoMediaFrameFormat {
    pub fn Width(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Width)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn Height(&self) -> Result<u32> {
        unsafe {
            let mut r = 0u32;
            (Interface::vtable(self).Height)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IMediaFrameFormat,
    IMediaFrameFormat_Vtbl,
    0x71902b4e_b279_4a97_a9db_bd5a2fb78f39
);
#[repr(C)]
pub struct IMediaFrameFormat_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub MajorType: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Subtype: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub FrameRate: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Properties: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub VideoFormat: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameFormat(IUnknown);
interface_hierarchy!(MediaFrameFormat, IUnknown, IInspectable);
unsafe impl Interface for MediaFrameFormat {
    type Vtable = IMediaFrameFormat_Vtbl;
    const IID: GUID = IMediaFrameFormat::IID;
}
impl RuntimeName for MediaFrameFormat {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameFormat";
}
impl RuntimeType for MediaFrameFormat {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameFormat>();
}
impl MediaFrameFormat {
    pub fn FrameRate(&self) -> Result<MediaRatio> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).FrameRate)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn VideoFormat(&self) -> Result<VideoMediaFrameFormat> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).VideoFormat)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IMediaFrameSourceInfo,
    IMediaFrameSourceInfo_Vtbl,
    0x87bdc9cd_4601_408f_91cf_038318cd0af3
);
#[repr(C)]
pub struct IMediaFrameSourceInfo_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Id: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub MediaStreamType: unsafe extern "system" fn(*mut c_void, *mut MediaStreamType) -> HRESULT,
    pub SourceKind: unsafe extern "system" fn(*mut c_void, *mut MediaFrameSourceKind) -> HRESULT,
    pub SourceGroup: usize,
    pub DeviceInformation: usize,
    pub Properties: usize,
    pub CoordinateSystem: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameSourceInfo(IUnknown);
interface_hierarchy!(MediaFrameSourceInfo, IUnknown, IInspectable);
unsafe impl Interface for MediaFrameSourceInfo {
    type Vtable = IMediaFrameSourceInfo_Vtbl;
    const IID: GUID = IMediaFrameSourceInfo::IID;
}
impl RuntimeName for MediaFrameSourceInfo {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameSourceInfo";
}
impl RuntimeType for MediaFrameSourceInfo {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameSourceInfo>();
}
impl MediaFrameSourceInfo {
    pub fn MediaStreamType(&self) -> Result<MediaStreamType> {
        unsafe {
            let mut r = MediaStreamType::default();
            (Interface::vtable(self).MediaStreamType)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
    pub fn SourceKind(&self) -> Result<MediaFrameSourceKind> {
        unsafe {
            let mut r = MediaFrameSourceKind::default();
            (Interface::vtable(self).SourceKind)(Interface::as_raw(self), &mut r).map(|| r)
        }
    }
}

define_interface!(
    IMediaFrameSource,
    IMediaFrameSource_Vtbl,
    0xd6782953_90db_46a8_8add_2aa884a8d253
);
#[repr(C)]
pub struct IMediaFrameSource_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub Info: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Controller: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SupportedFormats: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CurrentFormat: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetFormatAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub FormatChanged: usize,
    pub RemoveFormatChanged: usize,
    pub TryGetCameraIntrinsics: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameSource(IUnknown);
interface_hierarchy!(MediaFrameSource, IUnknown, IInspectable);
unsafe impl Interface for MediaFrameSource {
    type Vtable = IMediaFrameSource_Vtbl;
    const IID: GUID = IMediaFrameSource::IID;
}
impl RuntimeName for MediaFrameSource {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameSource";
}
impl RuntimeType for MediaFrameSource {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameSource>();
}
unsafe impl Send for MediaFrameSource {}
impl MediaFrameSource {
    pub fn Info(&self) -> Result<MediaFrameSourceInfo> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).Info)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn SupportedFormats(&self) -> Result<IVectorView<MediaFrameFormat>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).SupportedFormats)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn CurrentFormat(&self) -> Result<MediaFrameFormat> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).CurrentFormat)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn SetFormatAsync<P0: Param<MediaFrameFormat>>(&self, format: P0) -> Result<IAsyncAction> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).SetFormatAsync)(
                Interface::as_raw(self),
                format.param().abi(),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IVideoMediaFrame,
    IVideoMediaFrame_Vtbl,
    0x00dd4ccb_32bd_4fe1_a013_7cc13cf5dbcf
);
#[repr(C)]
pub struct IVideoMediaFrame_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub FrameReference: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub VideoFormat: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SoftwareBitmap: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub Direct3DSurface: usize,
    pub CameraIntrinsics: usize,
    pub InfraredMediaFrame: usize,
    pub DepthMediaFrame: usize,
    pub GetVideoFrame: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoMediaFrame(IUnknown);
interface_hierarchy!(VideoMediaFrame, IUnknown, IInspectable);
unsafe impl Interface for VideoMediaFrame {
    type Vtable = IVideoMediaFrame_Vtbl;
    const IID: GUID = IVideoMediaFrame::IID;
}
impl RuntimeName for VideoMediaFrame {
    const NAME: &'static str = "Windows.Media.Capture.Frames.VideoMediaFrame";
}
impl RuntimeType for VideoMediaFrame {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IVideoMediaFrame>();
}
impl VideoMediaFrame {
    pub fn SoftwareBitmap(&self) -> Result<SoftwareBitmap> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).SoftwareBitmap)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
}

define_interface!(
    IMediaFrameReference,
    IMediaFrameReference_Vtbl,
    0xf6b88641_f0dc_4044_8dc9_961cedd05bad
);
#[repr(C)]
pub struct IMediaFrameReference_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SourceKind: usize,
    pub Format: usize,
    pub SystemRelativeTime: usize,
    pub Duration: usize,
    pub Properties: usize,
    pub BufferMediaFrame: usize,
    pub VideoMediaFrame: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CoordinateSystem: usize,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameReference(IUnknown);
interface_hierarchy!(MediaFrameReference, IUnknown, IInspectable);
required_hierarchy!(MediaFrameReference, IClosable);
unsafe impl Interface for MediaFrameReference {
    type Vtable = IMediaFrameReference_Vtbl;
    const IID: GUID = IMediaFrameReference::IID;
}
impl RuntimeName for MediaFrameReference {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameReference";
}
impl RuntimeType for MediaFrameReference {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameReference>();
}
impl MediaFrameReference {
    pub fn VideoMediaFrame(&self) -> Result<VideoMediaFrame> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).VideoMediaFrame)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    IMediaFrameArrivedEventArgs,
    IMediaFrameArrivedEventArgs_Vtbl,
    0x0b430add_a490_4435_ada1_9affd55239f7
);
#[repr(C)]
pub struct IMediaFrameArrivedEventArgs_Vtbl {
    pub base__: IInspectable_Vtbl,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameArrivedEventArgs(IUnknown);
interface_hierarchy!(MediaFrameArrivedEventArgs, IUnknown, IInspectable);
unsafe impl Interface for MediaFrameArrivedEventArgs {
    type Vtable = IMediaFrameArrivedEventArgs_Vtbl;
    const IID: GUID = IMediaFrameArrivedEventArgs::IID;
}
impl RuntimeName for MediaFrameArrivedEventArgs {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameArrivedEventArgs";
}
impl RuntimeType for MediaFrameArrivedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameArrivedEventArgs>();
}
unsafe impl Send for MediaFrameArrivedEventArgs {}

define_interface!(
    IMediaFrameReader,
    IMediaFrameReader_Vtbl,
    0xe4c94395_2028_48ed_90b0_d1c1b162e24c
);
#[repr(C)]
pub struct IMediaFrameReader_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub FrameArrived: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub RemoveFrameArrived: unsafe extern "system" fn(*mut c_void, i64) -> HRESULT,
    pub TryAcquireLatestFrame: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub StartAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub StopAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IMediaFrameReader2,
    IMediaFrameReader2_Vtbl,
    0x871127b3_8531_4050_87cc_a13733cf3e9b
);
#[repr(C)]
pub struct IMediaFrameReader2_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetAcquisitionMode:
        unsafe extern "system" fn(*mut c_void, MediaFrameReaderAcquisitionMode) -> HRESULT,
    pub AcquisitionMode:
        unsafe extern "system" fn(*mut c_void, *mut MediaFrameReaderAcquisitionMode) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaFrameReader(IUnknown);
interface_hierarchy!(MediaFrameReader, IUnknown, IInspectable);
required_hierarchy!(MediaFrameReader, IClosable);
unsafe impl Interface for MediaFrameReader {
    type Vtable = IMediaFrameReader_Vtbl;
    const IID: GUID = IMediaFrameReader::IID;
}
impl RuntimeName for MediaFrameReader {
    const NAME: &'static str = "Windows.Media.Capture.Frames.MediaFrameReader";
}
impl RuntimeType for MediaFrameReader {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaFrameReader>();
}
unsafe impl Send for MediaFrameReader {}
unsafe impl Sync for MediaFrameReader {}
impl MediaFrameReader {
    pub fn FrameArrived<P0: Param<TypedEventHandler<Self, MediaFrameArrivedEventArgs>>>(
        &self,
        handler: P0,
    ) -> Result<i64> {
        unsafe {
            let mut token = 0i64;
            (Interface::vtable(self).FrameArrived)(
                Interface::as_raw(self),
                handler.param().abi(),
                &mut token,
            )
            .map(|| token)
        }
    }
    pub fn RemoveFrameArrived(&self, token: i64) -> Result<()> {
        unsafe { (Interface::vtable(self).RemoveFrameArrived)(Interface::as_raw(self), token).ok() }
    }
    pub fn TryAcquireLatestFrame(&self) -> Result<MediaFrameReference> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).TryAcquireLatestFrame)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn StartAsync(&self) -> Result<IAsyncOperation<MediaFrameReaderStartStatus>> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).StartAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn StopAsync(&self) -> Result<IAsyncAction> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).StopAsync)(Interface::as_raw(self), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn SetAcquisitionMode(&self, value: MediaFrameReaderAcquisitionMode) -> Result<()> {
        let this = Interface::cast::<IMediaFrameReader2>(self)?;
        unsafe {
            (Interface::vtable(&this).SetAcquisitionMode)(Interface::as_raw(&this), value).ok()
        }
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

define_interface!(
    IMediaCaptureInitializationSettings,
    IMediaCaptureInitializationSettings_Vtbl,
    0x9782ba70_ea65_4900_9356_8ca887726884
);
#[repr(C)]
pub struct IMediaCaptureInitializationSettings_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SetAudioDeviceId: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub AudioDeviceId: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetVideoDeviceId: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub VideoDeviceId: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub SetStreamingCaptureMode:
        unsafe extern "system" fn(*mut c_void, StreamingCaptureMode) -> HRESULT,
    pub StreamingCaptureMode:
        unsafe extern "system" fn(*mut c_void, *mut StreamingCaptureMode) -> HRESULT,
    pub SetPhotoCaptureSource: usize,
    pub PhotoCaptureSource: usize,
}
define_interface!(
    IMediaCaptureInitializationSettings5,
    IMediaCaptureInitializationSettings5_Vtbl,
    0xd5a2e3b8_2626_4e94_b7b3_5308a0f64b1a
);
#[repr(C)]
pub struct IMediaCaptureInitializationSettings5_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub SourceGroup: usize,
    pub SetSourceGroup: usize,
    pub SharingMode: unsafe extern "system" fn(*mut c_void, *mut MediaCaptureSharingMode) -> HRESULT,
    pub SetSharingMode: unsafe extern "system" fn(*mut c_void, MediaCaptureSharingMode) -> HRESULT,
    pub MemoryPreference:
        unsafe extern "system" fn(*mut c_void, *mut MediaCaptureMemoryPreference) -> HRESULT,
    pub SetMemoryPreference:
        unsafe extern "system" fn(*mut c_void, MediaCaptureMemoryPreference) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaCaptureInitializationSettings(IUnknown);
interface_hierarchy!(MediaCaptureInitializationSettings, IUnknown, IInspectable);
unsafe impl Interface for MediaCaptureInitializationSettings {
    type Vtable = IMediaCaptureInitializationSettings_Vtbl;
    const IID: GUID = IMediaCaptureInitializationSettings::IID;
}
impl RuntimeName for MediaCaptureInitializationSettings {
    const NAME: &'static str = "Windows.Media.Capture.MediaCaptureInitializationSettings";
}
impl RuntimeType for MediaCaptureInitializationSettings {
    const SIGNATURE: ConstBuffer =
        ConstBuffer::for_class::<Self, IMediaCaptureInitializationSettings>();
}
unsafe impl Send for MediaCaptureInitializationSettings {}
impl MediaCaptureInitializationSettings {
    pub fn new() -> Result<Self> {
        static SHARED: FactoryCache<MediaCaptureInitializationSettings, IGenericFactory> =
            FactoryCache::new();
        SHARED.call(|f| f.ActivateInstance::<Self>())
    }
    pub fn SetVideoDeviceId(&self, value: &HSTRING) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetVideoDeviceId)(
                Interface::as_raw(self),
                core::mem::transmute_copy(value),
            )
            .ok()
        }
    }
    pub fn SetStreamingCaptureMode(&self, value: StreamingCaptureMode) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetStreamingCaptureMode)(Interface::as_raw(self), value).ok()
        }
    }
    pub fn SetSharingMode(&self, value: MediaCaptureSharingMode) -> Result<()> {
        let this = Interface::cast::<IMediaCaptureInitializationSettings5>(self)?;
        unsafe { (Interface::vtable(&this).SetSharingMode)(Interface::as_raw(&this), value).ok() }
    }
    pub fn SetMemoryPreference(&self, value: MediaCaptureMemoryPreference) -> Result<()> {
        let this = Interface::cast::<IMediaCaptureInitializationSettings5>(self)?;
        unsafe {
            (Interface::vtable(&this).SetMemoryPreference)(Interface::as_raw(&this), value).ok()
        }
    }
}

define_interface!(
    IMediaCapture,
    IMediaCapture_Vtbl,
    0xc61afbb4_fb10_4a34_ac18_ca80d9c8e7ee
);
#[repr(C)]
pub struct IMediaCapture_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub InitializeAsync: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub InitializeWithSettingsAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}
define_interface!(
    IMediaCapture5,
    IMediaCapture5_Vtbl,
    0xda787c22_3a9b_4720_a71e_97900a316e5a
);
#[repr(C)]
pub struct IMediaCapture5_Vtbl {
    pub base__: IInspectable_Vtbl,
    pub RemoveEffectAsync: usize,
    pub PauseRecordWithResultAsync: usize,
    pub StopRecordWithResultAsync: usize,
    pub FrameSources: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub CreateFrameReaderAsync:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub CreateFrameReaderWithSubtypeAsync: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    pub CreateFrameReaderWithSubtypeAndSizeAsync: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        BitmapSize,
        *mut *mut c_void,
    ) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaCapture(IUnknown);
interface_hierarchy!(MediaCapture, IUnknown, IInspectable);
required_hierarchy!(MediaCapture, IClosable);
unsafe impl Interface for MediaCapture {
    type Vtable = IMediaCapture_Vtbl;
    const IID: GUID = IMediaCapture::IID;
}
impl RuntimeName for MediaCapture {
    const NAME: &'static str = "Windows.Media.Capture.MediaCapture";
}
impl RuntimeType for MediaCapture {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_class::<Self, IMediaCapture>();
}
unsafe impl Send for MediaCapture {}
unsafe impl Sync for MediaCapture {}
impl MediaCapture {
    pub fn new() -> Result<Self> {
        static SHARED: FactoryCache<MediaCapture, IGenericFactory> = FactoryCache::new();
        SHARED.call(|f| f.ActivateInstance::<Self>())
    }
    pub fn InitializeWithSettingsAsync<P0: Param<MediaCaptureInitializationSettings>>(
        &self,
        settings: P0,
    ) -> Result<IAsyncAction> {
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(self).InitializeWithSettingsAsync)(
                Interface::as_raw(self),
                settings.param().abi(),
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
    pub fn FrameSources(&self) -> Result<IMapView<HSTRING, MediaFrameSource>> {
        let this = Interface::cast::<IMediaCapture5>(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&this).FrameSources)(Interface::as_raw(&this), &mut r)
                .and_then(|| Type::from_abi(r))
        }
    }
    pub fn CreateFrameReaderWithSubtypeAndSizeAsync<P0: Param<MediaFrameSource>>(
        &self,
        input_source: P0,
        output_subtype: &HSTRING,
        output_size: BitmapSize,
    ) -> Result<IAsyncOperation<MediaFrameReader>> {
        let this = Interface::cast::<IMediaCapture5>(self)?;
        unsafe {
            let mut r = ptr::null_mut();
            (Interface::vtable(&this).CreateFrameReaderWithSubtypeAndSizeAsync)(
                Interface::as_raw(&this),
                input_source.param().abi(),
                core::mem::transmute_copy(output_subtype),
                output_size,
                &mut r,
            )
            .and_then(|| Type::from_abi(r))
        }
    }
    pub fn Close(&self) -> Result<()> {
        Interface::cast::<IClosable>(self)?.Close()
    }
}

// Interfaces used as default interfaces of runtime classes above (`for_class`).
impl RuntimeType for IAdaptiveNotificationText {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IBitmapDecoder {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for ICurrentSessionChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IGeoposition {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IGlobalSystemMediaTransportControlsSession {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IGlobalSystemMediaTransportControlsSessionManager {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IGlobalSystemMediaTransportControlsSessionMediaProperties {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaPropertiesChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IOcrLine {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IOcrResult {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IPlaybackInfoChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IRadio {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for ISessionsChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for ISoftwareBitmap {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IStorageFile {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for ITimelinePropertiesChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IUserNotification {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IUserNotificationChangedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IUserNotificationListener {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IBitmapBuffer {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IDeviceInformation {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IEnclosureLocation {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaCapture {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaCaptureInitializationSettings {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameArrivedEventArgs {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameFormat {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameReader {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameReference {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameSource {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaFrameSourceInfo {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IMediaRatio {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IVideoMediaFrame {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}

impl RuntimeType for IVideoMediaFrameFormat {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
