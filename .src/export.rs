//! A Work Process unit, loadable: the entry point and the work process
//! table `include/xmip_module.h` section 13 declares, over any [`Flow`]; and
//! a design format, loadable or linked: section 16's, over any
//! [`DesignFormat`](crate::DesignFormat) ([`design_format`]).
//!
//! A unit generated from a design names its program's bytes
//! ([`crate::generate`]); a unit written by hand names its flow:
//!
//! ```ignore
//! process::export_work_process!(PROGRAM, unit = "OrderApproval", version = (0, 1, 0));
//! process::export_work_process!(flow = MyFlow, unit = "Mine", version = (1, 0, 0));
//! ```
//!
//! and is built as a `cdylib`. A node opens it, resolves
//! `xmip_create_module_v1` and calls `advance` once a turn; the unit's crate
//! writes no `unsafe`. A panic is caught and answered as `PANIC`, never
//! unwound into the host; a program that does not hold together is refused
//! as the module is created, `MALFORMED`, with why in the host's log at
//! `XMIP_LOG_ERROR`: a refused create leaves `*out`, and so its
//! `last_error`, untouched (header section 7).

#![expect(
    unsafe_code,
    reason = "the far side of the C boundary, each block with its SAFETY comment"
)]

use core::ffi::c_void;

use xmip_core_abi::XMIP_ABI_VERSION;
use xmip_core_abi::ffi::{Slice, Str, VtableHeader, WireDescriptor, WorkProcessVtable};
/// The boundary's statuses and its one panic guard (specification section
/// 6), here so the entry point [`export_work_process!`](crate::export_work_process!) writes in a
/// module's crate reaches them.
pub use xmip_core_abi::{
    ffi::{Host, Module, status},
    guarded,
};

mod format;

pub use format::{DESIGN_FORMAT, design_format};

use crate::ProcessError;
use crate::flow::{Compiled, Flow};
use crate::form::{self, read_turn, write_acts};

/// The work process table's version this export implements.
pub const TRAIT_MAJOR: u32 = 1;
/// See [`TRAIT_MAJOR`].
pub const TRAIT_MINOR: u32 = 1;

/// What the descriptor names the trait by.
pub const MODULE: &str = "work-process";

/// `XMIP_LOG_ERROR`, header section 6.
const LOG_ERROR: i32 = 1;

/// The unit's name and its module's version, as the descriptor carries
/// them.
#[derive(Clone, Copy, Debug)]
pub struct Identity {
    pub unit: &'static str,
    pub version: (u32, u32, u32),
}

struct State {
    flow: Box<dyn Flow>,
    declared: Vec<u8>,
    table: WorkProcessVtable,
}

/// The flow a generated unit's program bytes make.
///
/// # Errors
/// The bytes are no program, or the program does not hold together.
pub fn compiled(program: &[u8]) -> Result<Box<dyn Flow>, ProcessError> {
    let program = form::read(program).map_err(|why| ProcessError::new(why.message))?;
    Compiled::new(program)
        .map(|compiled| Box::new(compiled) as Box<dyn Flow>)
        .map_err(|problems| ProcessError::new(problems.join("; ")))
}

/// The entry point's body. [`export_work_process!`](crate::export_work_process)
/// calls it from the one exported symbol.
///
/// # Safety
/// `host` and `out` must be null or valid for the call, as the header says of
/// `xmip_create_module_v1`. A null pointer or a foreign ABI version is
/// refused, never dereferenced into. A flow that is no flow is refused as
/// `MALFORMED`, its reason in the host's log.
pub unsafe fn create(
    host: *const c_void,
    out: *mut c_void,
    flow: Result<Box<dyn Flow>, ProcessError>,
    identity: Identity,
) -> i32 {
    let (host, out) = (host.cast::<Host<'_>>(), out.cast::<Module<'static>>());
    // SAFETY: the caller vouches for both, null or valid for the call.
    let host = match unsafe { admitted(&host, out) } {
        Ok(host) => host,
        Err(refused) => return refused,
    };
    let flow = match flow {
        Ok(flow) => flow,
        Err(refused) => {
            log_error(host, &refused.message);
            return status::MALFORMED;
        }
    };
    let declared = form::written(flow.declared());
    let state = Box::into_raw(Box::new(State {
        flow,
        declared,
        table: table(),
    }));
    // SAFETY: state was just made, alive until `destroy`; only its table's
    // address is taken, and the table lives in it as long.
    let table = unsafe { &raw const (*state).table };
    let made = Made {
        names: [identity.unit, MODULE, identity.unit],
        trait_version: (TRAIT_MAJOR, TRAIT_MINOR),
        version: identity.version,
        state: state.cast(),
        table: table.cast(),
        destroy: destroy::<State>,
    };
    // SAFETY: `admitted` found out non-null, and the caller vouches for it.
    unsafe { handed(out, &made) }
}

/// `host`, where a module may be made for it into `out`; else the status
/// that refuses it: a null pointer, or a foreign ABI version.
///
/// # Safety
/// Each is null or valid for the call.
unsafe fn admitted<'a>(
    host: &'a *const Host<'a>,
    out: *const Module<'static>,
) -> Result<&'a Host<'a>, i32> {
    if out.is_null() {
        return Err(status::INVALID);
    }
    // SAFETY: null, or valid for the call as the caller vouches.
    match unsafe { host.as_ref() } {
        None => Err(status::INVALID),
        Some(host) if host.abi_version != XMIP_ABI_VERSION => Err(status::UNSUPPORTED),
        Some(host) => Ok(host),
    }
}

/// A module made, as its host is handed it: its descriptor's provider,
/// module and standard, its versions, its state and the table in it.
struct Made {
    names: [&'static str; 3],
    trait_version: (u32, u32),
    version: (u32, u32, u32),
    state: *mut c_void,
    table: *const c_void,
    destroy: unsafe extern "C" fn(*mut c_void),
}

/// `made` written into `out`, `OK`.
///
/// # Safety
/// `out` is valid for the call.
unsafe fn handed(out: *mut Module<'static>, made: &Made) -> i32 {
    let [provider, module, standard] = made.names.map(Str::new);
    let (major, minor, patch) = made.version;
    let module = Module {
        descriptor: WireDescriptor {
            abi_version: XMIP_ABI_VERSION,
            provider,
            module,
            standard,
            trait_major: made.trait_version.0,
            trait_minor: made.trait_version.1,
            module_major: major,
            module_minor: minor,
            module_patch: patch,
        },
        state: made.state,
        vtable: made.table,
        last_error: Some(last_error),
        destroy: Some(made.destroy),
    };
    // SAFETY: the caller vouches for `out`.
    unsafe { *out = module };
    status::OK
}

/// `message` into `host`'s log at `XMIP_LOG_ERROR`, where it carries a
/// log: the reason a status alone does not say.
fn log_error(host: &Host<'_>, message: &str) {
    let Some(log) = host.log else {
        return;
    };
    // SAFETY: the host's own callback over its own ctx, called within
    // create as header section 6 allows; target and message are UTF-8 and
    // live for the call.
    unsafe { log(host.ctx, LOG_ERROR, Str::new(MODULE), Str::new(message)) };
}

/// Export a Work Process unit: the one symbol a node resolves,
/// `xmip_create_module_v1`, over a generated program's bytes or a flow
/// written by hand, named by its unit and its module's version.
#[macro_export]
macro_rules! export_work_process {
    (flow = $flow:expr, unit = $unit:literal,
     version = ($major:literal, $minor:literal, $patch:literal)) => {
        $crate::export_work_process!(@export
            Ok(Box::new($flow) as Box<dyn $crate::flow::Flow>), $unit, $major, $minor, $patch);
    };
    ($program:expr, unit = $unit:literal,
     version = ($major:literal, $minor:literal, $patch:literal)) => {
        $crate::export_work_process!(@export
            $crate::export::compiled($program), $unit, $major, $minor, $patch);
    };
    (@export $flow:expr, $unit:literal, $major:literal, $minor:literal, $patch:literal) => {
        /// The module's entry point, header section 1.
        ///
        /// # Safety
        /// Called by a host across the C boundary; see
        /// `process::export::create`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn xmip_create_module_v1(
            host: *const ::core::ffi::c_void,
            out: *mut ::core::ffi::c_void,
        ) -> i32 {
            // Nothing unwinds into the host (specification section 6).
            $crate::export::guarded($crate::export::status::PANIC, || {
                // Evaluated here, outside the unsafe block, so a caller's
                // expression is never run with unsafe permitted.
                let flow = $flow;
                let identity = $crate::export::Identity {
                    unit: $unit,
                    version: ($major, $minor, $patch),
                };
                // SAFETY: the host's pointers are passed through unchanged.
                unsafe { $crate::export::create(host, out, flow, identity) }
            })
        }
    };
}

const fn table() -> WorkProcessVtable {
    WorkProcessVtable {
        header: header((TRAIT_MAJOR, TRAIT_MINOR)),
        declared: Some(declared),
        advance: Some(advance),
        expected_completion: Some(expected_completion),
    }
}

/// The head of a table of the trait version `(major, minor)`: nothing here
/// is configured, and nothing runs between a start and a stop.
const fn header((trait_major, trait_minor): (u32, u32)) -> VtableHeader {
    VtableHeader {
        trait_major,
        trait_minor,
        configure: Some(configure),
        start: Some(lifecycle),
        stop: Some(lifecycle),
    }
}

unsafe extern "C" fn configure(_: *mut c_void, _: Str<'_>) -> i32 {
    status::OK
}

unsafe extern "C" fn lifecycle(_: *mut c_void) -> i32 {
    status::OK
}

unsafe extern "C" fn expected_completion(
    state: *mut c_void,
    instance: Slice<'_>,
    now_unix_nanos: i64,
    out_unix_nanos: *mut i64,
) -> i32 {
    if state.is_null() || out_unix_nanos.is_null() || instance.ptr.is_null() {
        return status::INVALID;
    }
    guarded(status::PANIC, || {
        // SAFETY: the live module's state is lent for this call.
        let state = unsafe { &*state.cast::<State>() };
        // SAFETY: the Instance bytes are lent for this call.
        let bytes = unsafe { core::slice::from_raw_parts(instance.ptr, instance.len) };
        let Ok(instance) = form::read::<crate::Instance>(bytes) else {
            return status::MALFORMED;
        };
        let Some(expected) = state
            .flow
            .expected_completion(&instance, i128::from(now_unix_nanos))
            .and_then(|expected| i64::try_from(expected).ok())
        else {
            return status::NOT_FOUND;
        };
        // SAFETY: out_unix_nanos is non-null and is the caller's writable output.
        unsafe { *out_unix_nanos = expected };
        status::OK
    })
}

unsafe extern "C" fn declared(state: *mut c_void, out: *mut Slice<'_>) -> i32 {
    if state.is_null() || out.is_null() {
        return status::INVALID;
    }
    guarded(status::PANIC, || {
        // SAFETY: state is the one `create` made, alive until `destroy`.
        let state = unsafe { &*state.cast::<State>() };
        // SAFETY: out is non-null and the caller's for the call.
        unsafe { *out = Slice::new(&state.declared) };
        status::OK
    })
}

unsafe extern "C" fn advance(
    state: *mut c_void,
    turn: Slice<'_>,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    if state.is_null() || out_len.is_null() || (turn.ptr.is_null() && turn.len > 0) {
        return status::INVALID;
    }
    guarded(status::PANIC, || {
        // SAFETY: state is the one `create` made; it is only read here.
        let state = unsafe { &*state.cast::<State>() };
        let bytes = if turn.len == 0 {
            &[][..]
        } else {
            // SAFETY: the header guarantees ptr..ptr+len for the call.
            unsafe { core::slice::from_raw_parts(turn.ptr, turn.len) }
        };
        let Ok((mut instance, event, now)) = read_turn(bytes) else {
            return status::MALFORMED;
        };
        let answer = state
            .flow
            .advance(&mut instance, &event, now)
            .map(|acts| (instance, acts));
        // SAFETY: out_len is non-null, and out and it the caller's for the call.
        unsafe { told(&write_acts(&answer), out, cap, out_len) }
    })
}

/// `answer` in the host's room, `OK`; where it does not fit, `CAPACITY`
/// with nothing written but the bytes it needs in `out_len`.
///
/// # Safety
/// `out` is null or holds `cap` bytes; `out_len` is writable.
unsafe fn told(answer: &[u8], out: *mut u8, cap: usize, out_len: *mut usize) -> i32 {
    // SAFETY: writable, as the caller vouches.
    unsafe { *out_len = answer.len() };
    if answer.len() > cap || out.is_null() {
        return status::CAPACITY;
    }
    // SAFETY: out holds cap bytes, and the answer fits in them.
    unsafe { core::ptr::copy_nonoverlapping(answer.as_ptr(), out, answer.len()) };
    status::OK
}

/// Empty, which the header permits: every call answers its outcome as a
/// status, and `advance` may be called from many threads at once, so no
/// one detail is "the most recent".
unsafe extern "C" fn last_error(_: *mut c_void) -> Str<'static> {
    Str::empty()
}

unsafe extern "C" fn destroy<Held>(state: *mut c_void) {
    if !state.is_null() {
        // SAFETY: state is the `Held` its entry point made, given back once.
        let state = unsafe { Box::from_raw(state.cast::<Held>()) };
        // What it holds drops in the module's code, guarded as any.
        guarded((), || drop(state));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// What the host's log heard: each line's level, target and message.
    static HEARD: Mutex<Vec<(i32, String, String)>> = Mutex::new(Vec::new());

    fn text(said: Str<'_>) -> String {
        if said.len == 0 {
            return String::new();
        }
        // SAFETY: the module passes UTF-8 it holds for the call.
        let bytes = unsafe { core::slice::from_raw_parts(said.ptr, said.len) };
        String::from_utf8_lossy(bytes).into_owned()
    }

    unsafe extern "C" fn log(_: *mut c_void, level: i32, target: Str<'_>, message: Str<'_>) {
        HEARD
            .lock()
            .expect("the log should lock")
            .push((level, text(target), text(message)));
    }

    #[test]
    fn a_flow_that_is_no_flow_is_refused_malformed_with_why_in_the_hosts_log() {
        let host = Host {
            abi_version: XMIP_ABI_VERSION,
            ctx: core::ptr::null_mut(),
            log: Some(log),
            cancelled: None,
            journey_id: None,
        };
        // SAFETY: all-zero is a valid `Module`: null pointers and `None`.
        let mut out: Module<'_> = unsafe { core::mem::zeroed() };
        let refused = Err(ProcessError::new("the program does not hold together"));
        let identity = Identity {
            unit: "Orders",
            version: (1, 0, 0),
        };
        // SAFETY: host and out are valid for the call.
        let answer = unsafe {
            create(
                (&raw const host).cast(),
                (&raw mut out).cast(),
                refused,
                identity,
            )
        };
        assert_eq!(answer, status::MALFORMED);
        assert!(
            out.state.is_null() && out.destroy.is_none(),
            "*out is left untouched"
        );
        assert_eq!(
            *HEARD.lock().expect("the log should lock"),
            [(
                LOG_ERROR,
                MODULE.to_string(),
                "the program does not hold together".to_string()
            )]
        );
    }
}
