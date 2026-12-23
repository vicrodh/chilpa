//! The extension a file goes by, from what the catalogue calls its codec and
//! from what its first bytes say.

/// The extension of a catalogue's codec name; `audio` when it says nothing.
pub fn extension(codec: Option<&str>) -> &str {
    match codec.unwrap_or("") {
        "flac" => "flac",
        "mp3" => "mp3",
        "aac" => "aac",
        "alac" | "m4a" | "mp4" => "m4a",
        "wav" | "pcm" => "wav",
        "ogg" | "vorbis" => "ogg",
        "opus" => "opus",
        "aiff" | "aif" => "aiff",
        "ape" => "ape",
        "dsf" => "dsf",
        "dff" => "dff",
        _ => "audio",
    }
}

/// The container the first bytes of a file name, by its usual extension.
pub fn container<'a>(header: &[u8], codec: &'a str, hint: Option<&'a str>) -> &'a str {
    if header.starts_with(b"fLaC") {
        return "flac";
    }
    if header.starts_with(b"OggS") {
        return "ogg";
    }
    if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"WAVE") {
        return "wav";
    }
    if header.starts_with(b"FORM") && matches!(header.get(8..12), Some(b"AIFF" | b"AIFC")) {
        return "aiff";
    }
    // A server can list both one-bit containers as the same "dsd".
    if header.starts_with(b"DSD ") {
        return "dsf";
    }
    if header.starts_with(b"FRM8") {
        return "dff";
    }
    let mut offset = 0usize;
    while let Some(box_header) = header.get(offset..offset.saturating_add(8)) {
        if matches!(&box_header[4..8], b"ftyp" | b"moov" | b"mdat") {
            return "m4a";
        }
        let length = u32::from_be_bytes(box_header[..4].try_into().unwrap()) as usize;
        if length < 8 {
            break;
        }
        offset = offset.saturating_add(length);
    }
    match codec {
        "vorbis" | "opus" => "ogg",
        "alac" => "m4a",
        "pcm" => hint.unwrap_or("wav"),
        "mp3" => "mp3",
        "aac" => "aac",
        "flac" => "flac",
        _ => hint.unwrap_or(codec),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bytes_win_over_the_codec() {
        assert_eq!(container(b"\0\0\0\x20ftypM4A ", "aac", Some("aac")), "m4a");
        assert_eq!(container(b"ID3\x04", "mp3", Some(extension(Some("mp3")))), "mp3");
        assert_eq!(container(b"MAC ", "ape", Some(extension(Some("ape")))), "ape");
        assert_eq!(extension(None), "audio");
    }
}
