//! I read the current engine report without opening equipment inspection.
use super::*;

impl crate::Chilpa {
    pub fn audio_signal_path(&self) -> String {
        let dsp = self.now.playing && !self.casting.active() && self.player.as_ref().is_some_and(|p| p.dsp().active());
        let gain = self.now.playing && !self.casting.active() && self.player.as_ref().is_some_and(|p| p.gain_active());
        let current = self.audio_now(dsp, gain);
        if !self.now.playing {
            return json!({"status":"idle","summary":chilpa_i18n::t("Nothing playing"),"stages":[]}).to_string();
        }
        if current["available"] != true {
            return json!({"status":"waiting","summary":chilpa_i18n::t("Waiting for output"),"stages":[]}).to_string();
        }
        let changed = current["samplesChanged"] == true;
        let cast = self.casting.active();
        let (status, summary) = if cast { ("cast", chilpa_i18n::t("Original audio")) }
            else if changed { ("processed", chilpa_i18n::t("Processing active")) }
            else if self.now.bit_perfect { ("unchanged", chilpa_i18n::t("Unchanged samples")) }
            else { ("unverified", chilpa_i18n::t("Path unverified")) };
        // The gain on the samples is named for what puts it there: the
        // normalization of a leveled track, Chilpa's volume under full, or
        // both. "Gain" alone read as normalization with it turned off.
        let leveled = if cast { None } else { self.normalization_said() };
        let level = self.player.as_ref().map_or(1.0, |player| player.volume());
        let (normalizing, lowered) = (gain && leveled.is_some(), gain && level != 1.0);
        let processing = match (cast, dsp, normalizing, lowered) {
            (true, ..) => chilpa_i18n::t("Receiver"),
            (_, true, true, true) => chilpa_i18n::t("DSP, normalization and volume"),
            (_, true, true, false) => chilpa_i18n::t("DSP and normalization"),
            (_, true, false, true) => chilpa_i18n::t("DSP and volume"),
            (_, true, false, false) if gain => chilpa_i18n::t("DSP and gain"),
            (_, true, false, false) => "DSP".into(),
            (_, false, true, true) => chilpa_i18n::t("Normalization and volume"),
            (_, false, true, false) => chilpa_i18n::t("Normalization"),
            (_, false, false, true) => chilpa_i18n::t("Volume"),
            _ if gain => chilpa_i18n::t("Gain"),
            _ if changed => chilpa_i18n::t("Format conversion"),
            _ => chilpa_i18n::t("Unchanged"),
        };
        // Only when the volume is all that changes the samples does full
        // volume leave them untouched.
        let alone = lowered && !dsp && !normalizing && current["converted"] != true;
        let volume = if lowered { self.volume_said(alone) } else { Vec::new() };
        let said = leveled.into_iter().chain(volume).collect::<Vec<_>>().join(" · ");
        let route = self.audio_output.route.as_ref();
        let mode = if cast { chilpa_i18n::t("Physical output unreported") }
            else { match route.and_then(|r| r.observation.exclusive) {
                Some(true) => chilpa_i18n::t("Exclusive"),
                Some(false) => chilpa_i18n::t("Shared"),
                None => chilpa_i18n::t("Mode not reported"),
            } };
        let destination = current["destination"].as_str().unwrap_or_default();
        let name = self.output_name(destination);
        json!({"status":status,"summary":summary,"detail":current["summary"],"stages":[
            {"label":chilpa_i18n::t("Source"),"value":self.now.quality.long(),"detail":current["source"]},
            {"label":chilpa_i18n::t("Processing"),"value":processing,"mode":said,"detail":current["processing"]},
            {"label":chilpa_i18n::t("Output"),"value":current["output"],"detail":current["readback"]},
            {"label":chilpa_i18n::t("Device"),"value":name,"mode":mode,"detail":current["readbackScope"]}
        ]}).to_string()
    }

    /// An output by the name Settings gives it ("Fosi Audio ZH3"), from
    /// the outputs as last listed; its id only when no list names it.
    pub(crate) fn output_name(&self, id: &str) -> String {
        self.outputs().into_iter().find(|output| output.id == id).map(|output| output.label)
            .or_else(|| self.audio_output.outputs.iter().find(|o| o["id"] == id).and_then(|o| o["label"].as_str()).map(str::to_string))
            .unwrap_or_else(|| id.to_string())
    }

    /// Where the playing track's normalization gain comes from, in words,
    /// and the gain it is at now. Nothing when the track is not leveled.
    pub(crate) fn normalization_said(&self) -> Option<String> {
        if !self.now.playing || self.casting.active() {
            return None;
        }
        let applied = self.player.as_ref()?.gain_now()?;
        Some(gain_said(applied, &self.now.server_label))
    }
}

/// A leveled track's gain in words: where it came from, in dB, and whether
/// its peak held it back. `server` names the music server that said it.
fn gain_said(applied: chilpa_core::loudness::Applied, server: &str) -> String {
    use chilpa_core::loudness::GainFrom;
    let from = match (applied.origin.from, applied.origin.said) {
        (GainFrom::Album, false) => chilpa_i18n::t("Album gain from the file's tags"),
        (GainFrom::Album, true) if server.is_empty() => chilpa_i18n::t("Album gain from the streaming service"),
        (GainFrom::Album, true) => chilpa_i18n::t_args("Album gain from {}", &[server]),
        (GainFrom::Track, false) => chilpa_i18n::t("Track gain from the file's tags"),
        (GainFrom::Track, true) if server.is_empty() => chilpa_i18n::t("Track gain from the streaming service"),
        (GainFrom::Track, true) => chilpa_i18n::t_args("Track gain from {}", &[server]),
        (GainFrom::Kept, _) => chilpa_i18n::t("Track gain kept from an earlier play"),
        (GainFrom::Measured, _) => chilpa_i18n::t("Measured by Chilpa"),
        (GainFrom::Partial, _) => chilpa_i18n::t("Measured by Chilpa over part of the track"),
        (GainFrom::Measuring, _) => chilpa_i18n::t("Not known yet: measuring"),
        (GainFrom::Live, _) => chilpa_i18n::t("Measured by Chilpa during this play"),
    };
    let mut said = vec![from, format!("{:+.1} dB", applied.db)];
    if applied.origin.limited {
        said.push(chilpa_i18n::t("held back from clipping"));
    }
    said.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::gain_said;
    use chilpa_core::loudness::{Applied, GainFrom, Origin};

    fn applied(from: GainFrom, said: bool, limited: bool, db: f32) -> Applied {
        Applied { origin: Origin { from, said, limited }, db }
    }

    #[test]
    fn the_gain_says_where_it_came_from() {
        assert_eq!(gain_said(applied(GainFrom::Album, false, false, -6.13), ""), "Album gain from the file's tags · -6.1 dB");
        assert_eq!(gain_said(applied(GainFrom::Track, true, false, -3.24), "Navidrome"), "Track gain from Navidrome · -3.2 dB");
        assert_eq!(gain_said(applied(GainFrom::Track, true, false, 0.0), ""), "Track gain from the streaming service · +0.0 dB");
        assert_eq!(gain_said(applied(GainFrom::Measured, false, true, 1.0), ""), "Measured by Chilpa · +1.0 dB · held back from clipping");
        assert_eq!(gain_said(applied(GainFrom::Live, false, false, -2.0), ""), "Measured by Chilpa during this play · -2.0 dB");
    }

    #[test]
    fn the_device_is_named_as_settings_names_it() {
        let output = chilpa_core::Output {
            id: "pipewire:alsa_output.usb-Fosi_Fosi_Audio_ZH3-00.analog-stereo".into(),
            label: "Fosi Audio ZH3".into(),
            detail: String::new(),
            bit_perfect: false,
        };
        let app = crate::Chilpa::with_listed(Vec::new(), vec![output]);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !app.outputs_listed() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.outputs_listed(), "the stand-in did not answer within ten seconds");
        assert_eq!(app.output_name("pipewire:alsa_output.usb-Fosi_Fosi_Audio_ZH3-00.analog-stereo"), "Fosi Audio ZH3");
        assert_eq!(app.output_name("alsa:hw:9,0"), "alsa:hw:9,0", "an output no list names keeps its id");
    }
}
