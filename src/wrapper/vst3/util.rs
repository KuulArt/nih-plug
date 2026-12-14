use std::cmp;
use std::ops::Deref;
use std::ptr::NonNull;
use vst3::com_scrape_types::{InterfaceList, Wrapper};
use vst3::Steinberg::Vst::TChar;
use vst3::{Class, ComWrapper, Interface};
use widestring::U16CString;

/// When `Plugin::MIDI_INPUT` is set to `MidiConfig::MidiCCs` or higher then we'll register 130*16
/// additional parameters to handle MIDI CCs, channel pressure, and pitch bend, in that order.
/// The `vst3` crate doesn't expose these constants.
pub const VST3_MIDI_CCS: u32 = 130;
pub const VST3_MIDI_CHANNELS: u32 = 16;
/// The number of parameters we'll need to register if the plugin accepts MIDI CCs.
pub const VST3_MIDI_NUM_PARAMS: u32 = VST3_MIDI_CCS * VST3_MIDI_CHANNELS;
/// The start of the MIDI CC parameter ranges. We'll print an assertion failure if any of the
/// plugin's parameters overlap with this range. The mapping to a parameter index is
/// `VST3_MIDI_PARAMS_START + (cc_idx + (channel * VST3_MIDI_CCS))`.
pub const VST3_MIDI_PARAMS_START: u32 = VST3_MIDI_PARAMS_END - VST3_MIDI_NUM_PARAMS;
/// The (exclusive) end of the MIDI CC parameter range. Anything above this is reserved by the host.
pub const VST3_MIDI_PARAMS_END: u32 = 1 << 31;

/// Early exit out of a VST3 function when one of the passed pointers is null
macro_rules! check_null_ptr {
    ($ptr:expr $(, $ptrs:expr)* $(, )?) => {
        check_null_ptr_msg!("Null pointer passed to function", $ptr $(, $ptrs)*)
    };
}

/// The same as [`check_null_ptr!`], but with a custom message.
macro_rules! check_null_ptr_msg {
    ($msg:expr, $ptr:expr $(, $ptrs:expr)* $(, )?) => {
        if $ptr.is_null() $(|| $ptrs.is_null())* {
            nih_debug_assert_failure!($msg);
            return kInvalidArgument;
        }
    };
}

/// Declares a one-method COM interface the `vst3` crate doesn't have, laid out the way the crate's
/// generated bindings are: the interface pointer type, its vtable, the `{Name}Trait` a class
/// implements (and that a `ComPtr` to the interface can call), and the vtable for a class. `iid`
/// takes the four words of the C++ `DECLARE_CLASS_IID`/`INLINE_UID`.
macro_rules! com_interface {
    (
        $(#[$attr:meta])*
        pub interface $name:ident {
            iid: ($a:expr, $b:expr, $c:expr, $d:expr),
            vtbl: $vtbl:ident,
            trait: $trait_:ident,
            $(#[$mattr:meta])*
            fn $method:ident(&self $(, $arg:ident: $arg_ty:ty)* $(,)?) -> $ret:ty;
        }
    ) => {
        $(#[$attr])*
        #[repr(C)]
        #[derive(Copy, Clone)]
        pub struct $name {
            pub vtbl: *const $vtbl,
        }

        unsafe impl Send for $name {}
        unsafe impl Sync for $name {}
        unsafe impl ::vst3::com_scrape_types::Inherits<::vst3::Steinberg::FUnknown> for $name {}

        impl ::vst3::com_scrape_types::Unknown for $name {
            #[inline]
            unsafe fn query_interface(
                this: *mut Self,
                iid: &::vst3::com_scrape_types::Guid,
            ) -> Option<*mut ::std::ffi::c_void> {
                <::vst3::Steinberg::FUnknown as ::vst3::com_scrape_types::Unknown>::query_interface(
                    this as *mut ::vst3::Steinberg::FUnknown,
                    iid,
                )
            }

            #[inline]
            unsafe fn add_ref(this: *mut Self) -> usize {
                <::vst3::Steinberg::FUnknown as ::vst3::com_scrape_types::Unknown>::add_ref(
                    this as *mut ::vst3::Steinberg::FUnknown,
                )
            }

            #[inline]
            unsafe fn release(this: *mut Self) -> usize {
                <::vst3::Steinberg::FUnknown as ::vst3::com_scrape_types::Unknown>::release(
                    this as *mut ::vst3::Steinberg::FUnknown,
                )
            }
        }

        unsafe impl ::vst3::com_scrape_types::Interface for $name {
            type Vtbl = $vtbl;
            const IID: ::vst3::com_scrape_types::Guid =
                $crate::wrapper::vst3::util::tuid_as_guid(::vst3::uid($a, $b, $c, $d));

            #[inline]
            fn inherits(iid: &::vst3::com_scrape_types::Guid) -> bool {
                iid == &Self::IID
                    || <::vst3::Steinberg::FUnknown as ::vst3::com_scrape_types::Interface>::inherits(
                        iid,
                    )
            }
        }

        #[repr(C)]
        #[derive(Copy, Clone)]
        #[allow(non_snake_case)]
        pub struct $vtbl {
            pub base: ::vst3::Steinberg::FUnknownVtbl,
            pub $method: unsafe extern "system" fn(this: *mut $name $(, $arg: $arg_ty)*) -> $ret,
        }

        #[allow(non_snake_case)]
        pub trait $trait_ {
            $(#[$mattr])*
            unsafe fn $method(&self $(, $arg: $arg_ty)*) -> $ret;
        }

        impl<P> $trait_ for P
        where
            P: ::vst3::com_scrape_types::SmartPtr,
            P::Target: ::vst3::com_scrape_types::Inherits<$name>,
        {
            #[inline]
            unsafe fn $method(&self $(, $arg: $arg_ty)*) -> $ret {
                let ptr = self.ptr() as *mut $name;
                ((*(*ptr).vtbl).$method)(ptr $(, $arg)*)
            }
        }

        impl $name {
            const fn make_vtbl<C, W, const OFFSET: isize>() -> $vtbl
            where
                C: $trait_ + ::vst3::Class,
                W: ::vst3::com_scrape_types::Wrapper<C>,
            {
                #[allow(non_snake_case)]
                unsafe extern "system" fn $method<C, W, const OFFSET: isize>(
                    this: *mut $name
                    $(, $arg: $arg_ty)*
                ) -> $ret
                where
                    C: $trait_ + ::vst3::Class,
                    W: ::vst3::com_scrape_types::Wrapper<C>,
                {
                    let header_ptr =
                        (this as *mut u8).offset(-OFFSET) as *mut ::vst3::com_scrape_types::Header<C>;
                    let ptr = <W as ::vst3::com_scrape_types::Wrapper<C>>::data_from_header(header_ptr);
                    (*ptr).$method($($arg),*)
                }

                $vtbl {
                    base: ::vst3::Steinberg::FUnknown::make_vtbl::<C, W, OFFSET>(),
                    $method: $method::<C, W, OFFSET>,
                }
            }
        }

        unsafe impl<C, W, const OFFSET: isize> ::vst3::com_scrape_types::Construct<C, W, OFFSET>
            for $name
        where
            C: $trait_ + ::vst3::Class,
            W: ::vst3::com_scrape_types::Wrapper<C>,
        {
            const OBJ: Self = $name {
                vtbl: &Self::make_vtbl::<C, W, OFFSET>(),
            };
        }
    };
}

/// A `TUID` as the [`Guid`][vst3::com_scrape_types::Guid] interfaces are queried by. The `vst3`
/// crate's own version of this is private.
pub const fn tuid_as_guid(tuid: vst3::Steinberg::TUID) -> vst3::com_scrape_types::Guid {
    let mut guid = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        guid[i] = tuid[i] as u8;
        i += 1;
    }

    guid
}

/// The same as [`strlcpy()`], but for VST3's fun UTF-16 strings instead.
pub fn u16strlcpy(dest: &mut [TChar], src: &str) {
    if dest.is_empty() {
        return;
    }

    let src_utf16 = match U16CString::from_str(src) {
        Ok(s) => s,
        Err(err) => {
            nih_debug_assert_failure!("Invalid UTF-16 string: {}", err);
            return;
        }
    };
    let src_utf16_chars = src_utf16.as_slice();

    // Make sure there's always room for a null terminator
    let copy_len = cmp::min(dest.len() - 1, src_utf16_chars.len());
    dest[..copy_len].copy_from_slice(&src_utf16_chars[..copy_len]);
    dest[copy_len] = 0;
}

/// An owning reference to one of our own COM objects, i.e. a `C` that lives in a [`ComWrapper`].
/// The `vst3` crate's `ComPtr` only points to interfaces.
pub struct ObjectPtr<C: Class> {
    ptr: NonNull<C>,
}

impl<C: Class> Deref for ObjectPtr<C> {
    type Target = C;

    fn deref(&self) -> &Self::Target {
        unsafe { self.ptr.as_ref() }
    }
}

impl<C: Class> ObjectPtr<C> {
    /// Create a smart pointer for an existing reference counted object.
    ///
    /// # Safety
    ///
    /// `obj` must live in a [`ComWrapper`].
    pub unsafe fn from_wrapped(obj: &C) -> Self {
        let ptr = NonNull::from(obj);
        <ComWrapper<C> as Wrapper<C>>::add_ref(ptr.as_ptr());

        Self { ptr }
    }
}

impl<C: Class> Drop for ObjectPtr<C> {
    fn drop(&mut self) {
        unsafe { <ComWrapper<C> as Wrapper<C>>::release(self.ptr.as_ptr()) };
    }
}

/// SAFETY: Sharing these pointers across threads is safe as they have internal atomic reference
/// counting, so as long as an `ObjectPtr<T>` handle exists the object will stay alive.
unsafe impl<C: Class> Send for ObjectPtr<C> {}
unsafe impl<C: Class> Sync for ObjectPtr<C> {}

/// A pointer to `obj`'s `I` interface, without touching its reference count, or `None` if `I` is not
/// in `C`'s interface list.
///
/// # Safety
///
/// `obj` must live in a [`ComWrapper`], and `I` must be in `C`'s interface list.
pub unsafe fn interface_ptr<C: Class, I: Interface>(obj: &C) -> Option<*mut I> {
    let header = <ComWrapper<C> as Wrapper<C>>::header_from_data(obj as *const C as *mut C);
    let offset = C::Interfaces::query(&I::IID)?;

    Some((header as *mut u8).offset(offset) as *mut I)
}

#[cfg(test)]
mod miri {
    use widestring::U16CStr;

    use super::*;

    #[test]
    fn u16strlcpy_normal() {
        let mut dest = [0; 256];
        u16strlcpy(&mut dest, "Hello, world!");

        assert_eq!(
            unsafe { U16CStr::from_ptr_str(dest.as_ptr()) }
                .to_string()
                .unwrap(),
            "Hello, world!"
        );
    }

    #[test]
    fn u16strlcpy_overflow() {
        let mut dest = [0; 6];
        u16strlcpy(&mut dest, "Hello, world!");

        assert_eq!(
            unsafe { U16CStr::from_ptr_str(dest.as_ptr()) }
                .to_string()
                .unwrap(),
            "Hello"
        );
    }
}
