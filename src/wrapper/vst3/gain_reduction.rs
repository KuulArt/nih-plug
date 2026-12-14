//! PreSonus' `IGainReductionInfo` VST3 extension. These extensions are not part of the VST3 SDK or
//! the `vst3` crate. The original header can be found at
//! <https://git.ardour.org/ardour/ardour/src/branch/master/libs/vst3/pslextensions/ipslgainreduction.h>.

com_interface! {
    /// Lets the host query the plugin's current gain reduction so it can be displayed in the host's
    /// UI. Studio One and REAPER (`GainReduction_dB`) poll this periodically while the plugin is
    /// active.
    pub interface IGainReductionInfo {
        // DECLARE_CLASS_IID (IGainReductionInfo, 0x8E3C292C, 0x95924F9D, 0xB2590B1E, 0x100E4198)
        iid: (0x8E3C292C, 0x95924F9D, 0xB2590B1E, 0x100E4198),
        vtbl: IGainReductionInfoVtbl,
        trait: IGainReductionInfoTrait,
        /// The current gain reduction in decibels. This is either 0.0 (no gain reduction) or
        /// negative.
        fn getGainReductionValueInDb(&self) -> f64;
    }
}
