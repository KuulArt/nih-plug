//! Picks the [`AudioIOLayout`] a host asks for through `clap.configurable-audio-ports` (CLAP 1.2).
//! A request names a port of the current layout by direction and index and sets its channel
//! count; the ports it doesn't name keep theirs. The extension can't add or remove ports, so only
//! layouts with the current layout's ports qualify. clap-wrapper's AU and VST3 wrappers read a
//! plugin's alternate layouts only through this extension.

use clap_sys::ext::audio_ports::{CLAP_PORT_MONO, CLAP_PORT_STEREO};
use std::ffi::CStr;
use std::num::NonZeroU32;

use crate::prelude::AudioIOLayout;

/// One `clap_audio_port_configuration_request`, with the port type read.
#[derive(Debug, Clone, Copy)]
pub struct PortRequest<'a> {
    pub is_input: bool,
    pub port_index: u32,
    pub channel_count: u32,
    pub port_type: Option<&'a CStr>,
}

/// The channel counts of a layout's ports in the order the wrapper numbers them: the main port
/// first if there is one, then the auxiliary ports.
fn port_channels(layout: &AudioIOLayout, is_input: bool) -> impl Iterator<Item = u32> + '_ {
    let (main, aux) = if is_input {
        (layout.main_input_channels, layout.aux_input_ports)
    } else {
        (layout.main_output_channels, layout.aux_output_ports)
    };

    main.into_iter()
        .chain(aux.iter().copied())
        .map(NonZeroU32::get)
}

fn same_ports(a: &AudioIOLayout, b: &AudioIOLayout) -> bool {
    a.main_input_channels.is_some() == b.main_input_channels.is_some()
        && a.main_output_channels.is_some() == b.main_output_channels.is_some()
        && a.aux_input_ports.len() == b.aux_input_ports.len()
        && a.aux_output_ports.len() == b.aux_output_ports.len()
}

/// Whether a request is one a nih-plug port can describe. Ports only carry a channel count, so a
/// typed request must be mono with one channel or stereo with two (no surround or ambisonic maps).
fn request_is_valid(current: &AudioIOLayout, request: &PortRequest) -> bool {
    let num_ports = port_channels(current, request.is_input).count();
    if request.port_index as usize >= num_ports || request.channel_count == 0 {
        return false;
    }

    match request.port_type {
        None => true,
        Some(t) if t == CLAP_PORT_MONO => request.channel_count == 1,
        Some(t) if t == CLAP_PORT_STEREO => request.channel_count == 2,
        Some(_) => false,
    }
}

/// The index into `layouts` of the layout `requests` describe, starting from `current`, or `None`
/// if no layout has those ports. The current layout wins a tie so a no-op request renames nothing.
/// When a port is named twice, the last request counts.
pub fn layout_for_requests(
    layouts: &[AudioIOLayout],
    current: &AudioIOLayout,
    requests: &[PortRequest],
) -> Option<usize> {
    if !requests
        .iter()
        .all(|request| request_is_valid(current, request))
    {
        return None;
    }

    let wanted = |is_input: bool| {
        port_channels(current, is_input)
            .enumerate()
            .map(move |(index, channels)| {
                requests
                    .iter()
                    .rev()
                    .find(|r| r.is_input == is_input && r.port_index as usize == index)
                    .map_or(channels, |r| r.channel_count)
            })
    };
    let matches = |layout: &AudioIOLayout| {
        same_ports(layout, current)
            && port_channels(layout, true).eq(wanted(true))
            && port_channels(layout, false).eq(wanted(false))
    };

    layouts
        .iter()
        .position(|layout| layout == current && matches(layout))
        .or_else(|| layouts.iter().position(matches))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::{new_nonzero_u32, PortNames};

    const STEREO: AudioIOLayout = AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    };
    const MONO: AudioIOLayout = AudioIOLayout {
        main_input_channels: NonZeroU32::new(1),
        main_output_channels: NonZeroU32::new(1),
        ..AudioIOLayout::const_default()
    };
    const STEREO_SC: AudioIOLayout = AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(2)],
        names: PortNames {
            aux_inputs: &["Side Chain"],
            ..PortNames::const_default()
        },
        ..AudioIOLayout::const_default()
    };
    const MONO_SC: AudioIOLayout = AudioIOLayout {
        main_input_channels: NonZeroU32::new(1),
        main_output_channels: NonZeroU32::new(1),
        aux_input_ports: &[new_nonzero_u32(1)],
        ..AudioIOLayout::const_default()
    };

    fn req(is_input: bool, port_index: u32, channel_count: u32) -> PortRequest<'static> {
        PortRequest {
            is_input,
            port_index,
            channel_count,
            port_type: match channel_count {
                1 => Some(CLAP_PORT_MONO),
                2 => Some(CLAP_PORT_STEREO),
                _ => None,
            },
        }
    }

    #[test]
    fn main_ports_move_between_stereo_and_mono() {
        let layouts = [STEREO, MONO];
        let to_mono = [req(true, 0, 1), req(false, 0, 1)];
        assert_eq!(layout_for_requests(&layouts, &STEREO, &to_mono), Some(1));
        let to_stereo = [req(true, 0, 2), req(false, 0, 2)];
        assert_eq!(layout_for_requests(&layouts, &MONO, &to_stereo), Some(0));
    }

    #[test]
    fn an_undeclared_pair_is_refused() {
        let layouts = [STEREO, MONO];
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[req(true, 0, 1), req(false, 0, 2)]),
            None
        );
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[req(true, 0, 3), req(false, 0, 3)]),
            None
        );
        assert_eq!(
            layout_for_requests(&[STEREO], &STEREO, &[req(true, 0, 1), req(false, 0, 1)]),
            None
        );
    }

    #[test]
    fn unnamed_ports_keep_their_count() {
        let layouts = [STEREO, MONO];
        // Only the input moves: the output stays stereo, and no layout is 1 in / 2 out.
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[req(true, 0, 1)]),
            None
        );
        assert_eq!(layout_for_requests(&layouts, &STEREO, &[]), Some(0));
        assert_eq!(layout_for_requests(&layouts, &MONO, &[]), Some(1));
    }

    #[test]
    fn the_port_count_never_changes() {
        // From the side-chained layout only layouts with one aux input qualify, so the plain
        // stereo layout is out of reach even though its main ports match.
        let layouts = [STEREO_SC, STEREO, MONO_SC];
        let main_mono = [req(true, 0, 1), req(false, 0, 1)];
        assert_eq!(layout_for_requests(&layouts, &STEREO_SC, &main_mono), None);
        let all_mono = [req(true, 0, 1), req(true, 1, 1), req(false, 0, 1)];
        assert_eq!(
            layout_for_requests(&layouts, &STEREO_SC, &all_mono),
            Some(2)
        );
        assert_eq!(layout_for_requests(&layouts, &STEREO, &main_mono), None);
    }

    #[test]
    fn bad_requests_are_refused() {
        let layouts = [STEREO, MONO];
        // Past the last port.
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[req(true, 1, 2)]),
            None
        );
        // Zero channels.
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[req(true, 0, 0)]),
            None
        );
        // A type that contradicts the count.
        let wrong_type = PortRequest {
            port_type: Some(CLAP_PORT_STEREO),
            ..req(true, 0, 1)
        };
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[wrong_type, req(false, 0, 1)]),
            None
        );
        // An untyped request is read by its count.
        let untyped = |is_input| PortRequest {
            port_type: None,
            ..req(is_input, 0, 1)
        };
        assert_eq!(
            layout_for_requests(&layouts, &STEREO, &[untyped(true), untyped(false)]),
            Some(1)
        );
    }

    #[test]
    fn the_last_request_for_a_port_counts() {
        let layouts = [STEREO, MONO];
        let requests = [
            req(true, 0, 1),
            req(false, 0, 1),
            req(true, 0, 2),
            req(false, 0, 2),
        ];
        assert_eq!(layout_for_requests(&layouts, &MONO, &requests), Some(0));
    }
}
