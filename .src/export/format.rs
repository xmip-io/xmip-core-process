//! A design format as a module: the entry point and the design format table
//! `include/xmip_module.h` section 16 declares, over any [`DesignFormat`].
//! A program linking a format carries [`design_format`] as it is; a library
//! exports it, and the format's crate writes no `unsafe`:
//!
//! ```ignore
//! process::export_design_format!(MyFormat);
//! ```

use core::ffi::c_void;

use xmip_core_abi::ffi::{DesignFormatVtable, Host, Module, Str, status};
use xmip_core_abi::guarded;

use super::{Made, admitted, destroy, handed, header, told};
use crate::form::write_compiled;
use crate::{DesignFormat, NoResources};

/// What the descriptor names the design format trait by, header section 16.
pub const DESIGN_FORMAT: &str = "design-format";

/// The design format table's version this export implements.
const FORMAT_TRAIT: (u32, u32) = (1, 0);

struct FormatState {
    format: Box<dyn DesignFormat>,
    table: DesignFormatVtable,
}

/// The entry point of a module holding the design format `F`, whole: a
/// program linking the format carries it as it is, and a library exports it
/// by [`export_design_format!`](crate::export_design_format).
///
/// # Safety
/// As [`create`].
pub unsafe extern "C" fn design_format<F: DesignFormat + Default + 'static>(
    host: *const Host<'_>,
    out: *mut Module<'_>,
) -> i32 {
    guarded(status::PANIC, || {
        let out = out.cast::<Module<'static>>();
        // SAFETY: the caller vouches for both, null or valid for the call.
        if let Err(refused) = unsafe { admitted(&host, out) } {
            return refused;
        }
        let format = F::default();
        let (provider, word, version) = (format.provider(), format.format(), format.version());
        let state = Box::into_raw(Box::new(FormatState {
            format: Box::new(format),
            table: DesignFormatVtable {
                header: header(FORMAT_TRAIT),
                view: Some(view),
                edit: Some(edit),
                compile: Some(compile),
            },
        }));
        // SAFETY: as `create`'s: the table lives in the state just made.
        let table = unsafe { &raw const (*state).table };
        let made = Made {
            names: [provider, DESIGN_FORMAT, word],
            trait_version: FORMAT_TRAIT,
            version,
            state: state.cast(),
            table: table.cast(),
            destroy: destroy::<FormatState>,
        };
        // SAFETY: `admitted` found out non-null, and the caller vouches for it.
        unsafe { handed(out, &made) }
    })
}

/// Export a design format as a library: the one symbol a host resolves,
/// `xmip_create_module_v1`, over [`design_format`](crate::export::design_format).
#[macro_export]
macro_rules! export_design_format {
    ($format:ty) => {
        /// The module's entry point, header section 1.
        ///
        /// # Safety
        /// Called by a host across the C boundary; see
        /// `process::export::design_format`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn xmip_create_module_v1(
            host: *const $crate::export::Host<'_>,
            out: *mut $crate::export::Module<'_>,
        ) -> i32 {
            // SAFETY: the host's pointers are passed through unchanged.
            unsafe { $crate::export::design_format::<$format>(host, out) }
        }
    };
}

/// The room a host gives an answer: where, how much, and where its length goes.
type Room = (*mut u8, usize, *mut usize);

unsafe extern "C" fn view(
    state: *mut c_void,
    design: Str<'_>,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    let room = (out, cap, out_len);
    // SAFETY: the host's own, valid for the call.
    unsafe {
        drawn(state, [design, Str::empty()], room, |of, [design, _]| {
            of.view(design)
        })
    }
}

unsafe extern "C" fn edit(
    state: *mut c_void,
    design: Str<'_>,
    edit: Str<'_>,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    let room = (out, cap, out_len);
    // SAFETY: as `view`.
    unsafe {
        drawn(state, [design, edit], room, |of, [design, edit]| {
            of.edit(design, edit)
        })
    }
}

unsafe extern "C" fn compile(
    state: *mut c_void,
    design: Str<'_>,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
) -> i32 {
    let room = (out, cap, out_len);
    // SAFETY: as `view`.
    unsafe {
        drawn(state, [design, Str::empty()], room, |of, [design, _]| {
            Ok(write_compiled(&of.compile(design, &NoResources)))
        })
    }
}

/// What the format answers of `texts`, in the host's room: `OK`, or
/// `CONTRACT` with why in the room.
///
/// # Safety
/// The state `design_format` made, null or alive; each text readable for its
/// length; the room as [`told`] takes it, its length null or writable.
unsafe fn drawn<T: Into<Vec<u8>>>(
    state: *mut c_void,
    texts: [Str<'_>; 2],
    (out, cap, out_len): Room,
    answer: impl FnOnce(&dyn DesignFormat, [&str; 2]) -> Result<T, String>,
) -> i32 {
    if state.is_null() || out_len.is_null() {
        return status::INVALID;
    }
    guarded(status::PANIC, || {
        // SAFETY: state is the one `design_format` made; it is only read.
        let state = unsafe { &*state.cast::<FormatState>() };
        // SAFETY: the header guarantees each text for the call.
        let [Some(first), Some(second)] = texts.each_ref().map(|text| unsafe { read(text) }) else {
            return status::MALFORMED;
        };
        let (answered, bytes) = match answer(state.format.as_ref(), [first, second]) {
            Ok(answer) => (status::OK, answer.into()),
            Err(why) => (status::CONTRACT, why.into_bytes()),
        };
        // SAFETY: the host's room, its length writable.
        match unsafe { told(&bytes, out, cap, out_len) } {
            status::OK => answered,
            unfit => unfit,
        }
    })
}

/// A text the host lent, or `None` where it is not UTF-8.
///
/// # Safety
/// `text` is readable for its length while it is borrowed.
unsafe fn read<'a>(text: &'a Str<'_>) -> Option<&'a str> {
    if text.ptr.is_null() || text.len == 0 {
        return Some("");
    }
    // SAFETY: readable for its length, as the caller vouches.
    str::from_utf8(unsafe { core::slice::from_raw_parts(text.ptr, text.len) }).ok()
}
