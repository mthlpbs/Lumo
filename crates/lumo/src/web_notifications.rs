//! Evergreen WebView2 added NotificationReceived in ICoreWebView2_24.
//! Our pinned SDK ends at _22. Query the optional ABI at runtime.
use super::{notify, ICoreWebView2, ICoreWebView2_22_Vtbl, State};
use std::{
    cell::RefCell,
    ffi::c_void,
    rc::{Rc, Weak},
};
use windows::core::IUnknown_Vtbl;
use windows::core::{implement, interface, IUnknown, Interface, HRESULT};
type Raw = *mut c_void;
#[repr(C)]
pub struct Web24Vtbl {
    base: ICoreWebView2_22_Vtbl,
    post_with_objects: unsafe extern "system" fn(Raw, Raw, Raw) -> HRESULT,
    add: unsafe extern "system" fn(Raw, Raw, *mut i64) -> HRESULT,
    remove: unsafe extern "system" fn(Raw, i64) -> HRESULT,
}
windows_core::imp::define_interface!(Web24, Web24Vtbl, 0x39a7ad55_4287_5cc1_88a1_c6f458593824);
#[interface("89c5d598-8788-423b-be97-e6e01c0f9ee3")]
unsafe trait IReceive: IUnknown {
    fn invoke(&self, sender: Raw, args: Raw) -> HRESULT;
}
#[implement(IReceive)]
struct Receiver(Weak<RefCell<State>>);
impl IReceive_Impl for Receiver_Impl {
    unsafe fn invoke(&self, _sender: Raw, _args: Raw) -> HRESULT {
        if let Some(state) = self.0.upgrade() {
            if let Ok(mut st) = state.try_borrow_mut() {
                if !st.alerts && !_args.is_null() {
                    // ICoreWebView2NotificationReceivedEventArgs::put_Handled
                    #[repr(C)]
                    struct Args {
                        base: IUnknown_Vtbl,
                        origin: usize,
                        notification: usize,
                        set: unsafe extern "system" fn(Raw, i32) -> HRESULT,
                    }
                    let table = *(_args as *const *const Args);
                    return ((*table).set)(_args, 1);
                }
                if st.alerts && !st.closed && !st.visible {
                    st.unread = st.unread.saturating_add(1);
                    notify(st.owner);
                }
            }
        }
        // Leave Handled false. WebView2 owns the Windows toast and its click action.
        HRESULT(0)
    }
}
pub(super) fn attach(web: &ICoreWebView2, state: &Rc<RefCell<State>>) {
    if let Ok(v) = web.cast::<Web24>() {
        let receiver: IReceive = Receiver(Rc::downgrade(state)).into();
        let mut cookie = 0;
        unsafe {
            let _ = (v.vtable().add)(v.as_raw(), receiver.as_raw(), &mut cookie);
        }
    }
}
