#[macro_use]
mod util;

mod context;
mod factory;
mod gain_reduction;
mod inner;
mod note_expressions;
mod param_units;
mod reaper_embed;
pub mod subcategories;
mod view;
mod wrapper;

/// Re-export for the wrapper.
pub use ::vst3;
pub use factory::PluginInfo;
pub use wrapper::{create_instance, Wrapper};

/// Export one or more VST3 plugins from this library using the provided plugin types. The first
/// plugin's vendor information is used for the factory's information.
#[macro_export]
macro_rules! nih_export_vst3 {
    ($($plugin_ty:ty),+) => {
        // Earlier versions used a simple generic struct for this, but because we don't have
        // variadic generics (yet) we can't generate the struct for multiple plugin types without
        // macros. So instead we'll generate the implementation ad-hoc inside of this macro.
        #[doc(hidden)]
        mod vst3 {
            use ::std::collections::HashSet;

            // The `vst3` crate is imported from the VST3 wrapper module
            use $crate::wrapper::vst3::vst3::Steinberg::{
                kInvalidArgument, kResultOk, tresult, FIDString, FUnknown, IPluginFactory2Trait,
                IPluginFactory3, IPluginFactory3Trait, IPluginFactoryTrait, PClassInfo,
                PClassInfo2, PClassInfoW, PFactoryInfo,
            };
            use $crate::wrapper::vst3::vst3::Class;
            use $crate::wrapper::vst3::{create_instance, PluginInfo};

            // Because the `$plugin_ty`s are likely defined in the enclosing scope. This works even
            // if the types are not public because this is a child module.
            use super::*;

            // Sneaky way to get the number of expanded elements
            const PLUGIN_COUNT: usize = [$(stringify!($plugin_ty)),+].len();

            #[doc(hidden)]
            pub struct Factory {
                // This is a type erased version of the information stored on the plugin types
                plugin_infos: [PluginInfo; PLUGIN_COUNT],
            }

            // `IPluginFactory3` inherits the other two, so the host can query any of them
            impl Class for Factory {
                type Interfaces = (IPluginFactory3,);
            }

            impl Factory {
                pub fn new() -> Self {
                    let plugin_infos = [$(PluginInfo::for_plugin::<$plugin_ty>()),+];

                    if cfg!(debug_assertions) {
                        let unique_cids: HashSet<[u8; 16]> = plugin_infos.iter().map(|d| *d.cid).collect();
                        $crate::nih_debug_assert_eq!(
                            unique_cids.len(),
                            plugin_infos.len(),
                            "Duplicate VST3 class IDs found in `nih_export_vst3!()` call"
                        );
                    }

                    Self { plugin_infos }
                }
            }

            impl IPluginFactoryTrait for Factory {
                unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
                    if info.is_null() {
                        return kInvalidArgument;
                    }

                    // We'll use the first plugin's info for this
                    *info = self.plugin_infos[0].create_factory_info();

                    kResultOk
                }

                unsafe fn countClasses(&self) -> i32 {
                    self.plugin_infos.len() as i32
                }

                unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
                    if index < 0 || index >= self.plugin_infos.len() as i32 {
                        return kInvalidArgument;
                    }

                    *info = self.plugin_infos[index as usize].create_class_info();

                    kResultOk
                }

                unsafe fn createInstance(
                    &self,
                    cid: FIDString,
                    iid: FIDString,
                    obj: *mut *mut ::std::ffi::c_void,
                ) -> tresult {
                    // Can't use `check_null_ptr!()` here without polluting NIH-plug's general
                    // exports
                    if cid.is_null() || iid.is_null() || obj.is_null() {
                        return kInvalidArgument;
                    }
                    let cid = &*(cid as *const [u8; 16]);
                    let iid = &*(iid as *const [u8; 16]);

                    // Every failure path leaves null behind, per the SDK convention
                    *obj = std::ptr::null_mut();

                    // This is a poor man's way of treating `$plugin_ty` like an indexable array.
                    // Assuming `self.plugin_infos` is in the same order, we can simply check all of
                    // the registered plugin CIDs for matches using an unrolled loop.
                    let mut plugin_idx = 0;
                    $({
                        let plugin_info = &self.plugin_infos[plugin_idx];
                        if cid == plugin_info.cid {
                            // 99.999% of the times `iid` will be that of `IComponent`, but the
                            // caller is technically allowed to create an object for any support
                            // interface. We don't have a way to check whether our plugin supports
                            // the interface without creating it, but since the odds that a caller
                            // will create an object with an interface we don't support are
                            // basically zero this is not a problem.
                            if let Some(instance) = create_instance::<$plugin_ty>(iid) {
                                *obj = instance;

                                return kResultOk;
                            }
                        }

                        plugin_idx += 1;
                    })+

                    kInvalidArgument
                }
            }

            impl IPluginFactory2Trait for Factory {
                unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
                    if index < 0 || index >= self.plugin_infos.len() as i32 {
                        return kInvalidArgument;
                    }

                    *info = self.plugin_infos[index as usize].create_class_info_2();

                    kResultOk
                }
            }

            impl IPluginFactory3Trait for Factory {
                unsafe fn getClassInfoUnicode(
                    &self,
                    index: i32,
                    info: *mut PClassInfoW,
                ) -> tresult {
                    if index < 0 || index >= self.plugin_infos.len() as i32 {
                        return kInvalidArgument;
                    }

                    *info = self.plugin_infos[index as usize].create_class_info_unicode();

                    kResultOk
                }

                unsafe fn setHostContext(&self, _context: *mut FUnknown) -> tresult {
                    // We don't need to do anything with this
                    kResultOk
                }
            }
        }

        /// The VST3 plugin factory entry point.
        #[no_mangle]
        pub extern "system" fn GetPluginFactory() -> *mut ::std::ffi::c_void {
            let factory = $crate::wrapper::vst3::vst3::ComWrapper::new(self::vst3::Factory::new());

            factory
                .to_com_ptr::<$crate::wrapper::vst3::vst3::Steinberg::IPluginFactory>()
                .unwrap()
                .into_raw() as *mut ::std::ffi::c_void
        }

        // These two entry points are used on Linux, and they would theoretically also be used on
        // the BSDs:
        // https://github.com/steinbergmedia/vst3_public_sdk/blob/c3948deb407bdbff89de8fb6ab8500ea4df9d6d9/source/main/linuxmain.cpp#L47-L52
        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(all(target_family = "unix", not(target_os = "macos")))]
        pub extern "C" fn ModuleEntry(_lib_handle: *mut ::std::ffi::c_void) -> bool {
            $crate::wrapper::setup_logger();
            true
        }

        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(all(target_family = "unix", not(target_os = "macos")))]
        pub extern "C" fn ModuleExit() -> bool {
            true
        }

        // These two entry points are used on macOS:
        // https://github.com/steinbergmedia/vst3_public_sdk/blob/bc459feee68803346737901471441fd4829ec3f9/source/main/macmain.cpp#L60-L61
        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(target_os = "macos")]
        pub extern "C" fn bundleEntry(_lib_handle: *mut ::std::ffi::c_void) -> bool {
            $crate::wrapper::setup_logger();
            true
        }

        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(target_os = "macos")]
        pub extern "C" fn bundleExit() -> bool {
            true
        }

        // And these two entry points are used on Windows:
        // https://github.com/steinbergmedia/vst3_public_sdk/blob/bc459feee68803346737901471441fd4829ec3f9/source/main/dllmain.cpp#L59-L60
        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(target_os = "windows")]
        pub extern "system" fn InitDll() -> bool {
            $crate::wrapper::setup_logger();
            true
        }

        #[allow(missing_docs)]
        #[no_mangle]
        #[cfg(target_os = "windows")]
        pub extern "system" fn ExitDll() -> bool {
            true
        }
    };
}
