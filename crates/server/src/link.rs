//! Giving a sign-in link to the Millryte app, and to no other program.
//!
//! macOS looks after the app's named service and checks who is behind it. It checks the
//! messages a program **receives**, not the ones it sends: a link in the first message
//! would reach whoever holds the name, and the refusal would come afterwards. So the first
//! message holds no secret, and the link is only ever the reply to a message that macOS
//! has checked.

use std::time::Duration;

/// The app's service. Built in, like [`REQUIREMENT`]: neither may come from the start line
/// or the environment, or an agent could name a service of its own.
const SERVICE: &str = "au.com.deverge.millryte.links";

/// Apple's own chain, a Developer ID certificate, this company, and this one program. The
/// launcher and the app's other programs have the same company and another identifier.
pub const REQUIREMENT: &str = "anchor apple generic and identifier \"au.com.deverge.millryte\" \
     and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
     and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
     and certificate leaf[subject.OU] = \"X5QKPRCC72\"";

/// How long the app has to ask for the link.
const PATIENCE: Duration = Duration::from_secs(5);

/// Give the app the link it asked for with this ticket. The error never holds the link.
pub fn send(ticket: &str, link: &str) -> Result<(), String> {
    send_to(SERVICE, REQUIREMENT, PATIENCE, ticket, link)
}

#[cfg(not(target_os = "macos"))]
#[doc(hidden)]
pub fn send_to(_: &str, _: &str, _: Duration, _: &str, _: &str) -> Result<(), String> {
    Err("the Millryte app runs on macOS only".into())
}

/// [`send`], to a named service. Only the tests call this with another service.
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub fn send_to(
    service: &str,
    requirement: &str,
    patience: Duration,
    ticket: &str,
    link: &str,
) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use block2::RcBlock;
    use xpc::*;

    let text = |s: &str| std::ffi::CString::new(s).map_err(|_| "a zero byte".to_string());
    let (service, requirement) = (text(service)?, text(requirement)?);
    let (ticket_c, link, tool) = (text(ticket)?, text(link)?, text(crate::TOOL)?);
    let (done, outcome) = mpsc::channel::<Result<(), String>>();

    // SAFETY: the calls follow xpc_connection_create(3) and xpc_object(3). `c` is released
    // once, after it is cancelled; XPC keeps it and the copied blocks alive until the last
    // handler has run. The handlers own everything they use.
    unsafe {
        let c = xpc_connection_create_mach_service(service.as_ptr(), std::ptr::null_mut(), 0);
        // Before anything is sent or received.
        if xpc_connection_set_peer_code_signing_requirement(c, requirement.as_ptr()) != 0 {
            // A connection must be started before it may be let go.
            let nothing = RcBlock::new(|_: Obj| {});
            xpc_connection_set_event_handler(c, &nothing);
            xpc_connection_resume(c);
            xpc_connection_cancel(c);
            xpc_release(c);
            return Err("macOS does not accept the requirement".into());
        }
        let conn = c as usize;
        let mine = ticket.to_string();
        let given = AtomicBool::new(false);
        let handler = RcBlock::new(move |m: Obj| {
            let end = |r: Result<(), &str>| {
                let _ = done.send(r.map_err(str::to_string));
            };
            if std::ptr::eq(xpc_get_type(m), &raw const _xpc_type_dictionary) {
                // Only a message from a program that meets the requirement gets this far.
                let want = xpc_dictionary_get_string(m, c"want".as_ptr());
                if want.is_null()
                    || std::ffi::CStr::from_ptr(want).to_bytes() != mine.as_bytes()
                    || given.swap(true, Ordering::SeqCst)
                {
                    return;
                }
                let reply = xpc_dictionary_create_reply(m);
                if reply.is_null() {
                    return end(Err("the app asked in a way that has no reply"));
                }
                xpc_dictionary_set_string(reply, c"link".as_ptr(), link.as_ptr());
                xpc_connection_send_message(conn as Obj, reply);
                xpc_release(reply);
                let done = done.clone();
                let sent = RcBlock::new(move || {
                    let _ = done.send(Ok(()));
                });
                xpc_connection_send_barrier(conn as Obj, &sent);
            } else if std::ptr::eq(m, &raw const _xpc_error_peer_code_signing_requirement) {
                end(Err("the program that answered is not the Millryte app"));
            } else if std::ptr::eq(m, &raw const _xpc_error_connection_invalid) {
                end(Err("the Millryte app's service is not there"));
            } else if std::ptr::eq(m, &raw const _xpc_error_connection_interrupted) {
                end(Err("the Millryte app ended before it answered"));
            }
        });
        xpc_connection_set_event_handler(c, &handler);
        xpc_connection_resume(c);
        let hello = xpc_dictionary_create(std::ptr::null(), std::ptr::null(), 0);
        xpc_dictionary_set_string(hello, c"ticket".as_ptr(), ticket_c.as_ptr());
        xpc_dictionary_set_string(hello, c"tool".as_ptr(), tool.as_ptr());
        let start = std::time::Instant::now();
        xpc_connection_send_message(c, hello);
        xpc_release(hello);
        let r = outcome
            .recv_timeout(patience)
            .unwrap_or_else(|_| Err("the Millryte app did not answer".into()));
        if r.is_ok() {
            // The app can hear of the closing before it gets the reply, and the barrier does
            // not prevent that. So stay open for the whole time, answered or not.
            std::thread::sleep(patience.saturating_sub(start.elapsed()));
        }
        xpc_connection_cancel(c);
        xpc_release(c);
        r
    }
}

#[cfg(target_os = "macos")]
mod xpc {
    use std::ffi::{c_char, c_int, c_void};

    use block2::Block;

    pub type Obj = *mut c_void;

    extern "C" {
        pub static _xpc_type_dictionary: c_void;
        pub static _xpc_error_connection_interrupted: c_void;
        pub static _xpc_error_connection_invalid: c_void;
        pub static _xpc_error_peer_code_signing_requirement: c_void;
        pub fn xpc_connection_create_mach_service(
            name: *const c_char,
            queue: Obj,
            flags: u64,
        ) -> Obj;
        pub fn xpc_connection_set_peer_code_signing_requirement(
            c: Obj,
            requirement: *const c_char,
        ) -> c_int;
        pub fn xpc_connection_set_event_handler(c: Obj, handler: &Block<dyn Fn(Obj)>);
        pub fn xpc_connection_resume(c: Obj);
        pub fn xpc_connection_cancel(c: Obj);
        pub fn xpc_connection_send_message(c: Obj, message: Obj);
        pub fn xpc_connection_send_barrier(c: Obj, barrier: &Block<dyn Fn()>);
        pub fn xpc_get_type(o: Obj) -> *const c_void;
        pub fn xpc_release(o: Obj);
        pub fn xpc_dictionary_create(keys: *const c_void, values: *const c_void, n: usize) -> Obj;
        pub fn xpc_dictionary_create_reply(o: Obj) -> Obj;
        pub fn xpc_dictionary_set_string(o: Obj, key: *const c_char, value: *const c_char);
        pub fn xpc_dictionary_get_string(o: Obj, key: *const c_char) -> *const c_char;
    }
}
