// Fixed transceiver order: mic, rehearsal, camera, screen, presentation audio.
// Match the actual Opus payload in each m-section, never the first audio codec.
pub fn tune(sdp: &str) -> String {
    let mut sections = sdp.split("\r\nm=");
    let mut output = String::from(sections.next().unwrap_or_default());
    for (index, section) in sections.enumerate() {
        output.push_str("\r\nm=");
        if (index != 1 && index != 4) || !section.starts_with("audio ") {
            output.push_str(section);
            continue;
        }
        let Some(pt) = section.lines().find_map(|line| {
            let (id, codec) = line.strip_prefix("a=rtpmap:")?.split_once(' ')?;
            codec
                .to_ascii_lowercase()
                .starts_with("opus/48000")
                .then_some(id)
        }) else {
            output.push_str(section);
            continue;
        };
        let prefix = format!("a=fmtp:{pt} ");
        let mut lines = Vec::new();
        let mut matched = false;
        for line in section.lines() {
            if index == 1 && line.starts_with("a=ptime:") {
                continue;
            }
            if let Some(params) = line.strip_prefix(&prefix) {
                let mut values: Vec<_> = params
                    .split(';')
                    .map(str::trim)
                    .filter(|x| {
                        !x.is_empty()
                            && !matches!(
                                x.split('=').next(),
                                Some("stereo" | "sprop-stereo" | "maxaveragebitrate")
                            )
                    })
                    .collect();
                values.extend(["stereo=1", "sprop-stereo=1", "maxaveragebitrate=256000"]);
                lines.push(format!("{}{}", prefix, values.join(";")));
                matched = true;
            } else {
                lines.push(line.to_string());
            }
        }
        if !matched {
            lines.push(format!(
                "{prefix}stereo=1;sprop-stereo=1;maxaveragebitrate=256000"
            ));
        }
        if index == 1 {
            lines.push("a=ptime:10".into());
        }
        output.push_str(&lines.join("\r\n"));
        if section.ends_with("\r\n") {
            output.push_str("\r\n");
        }
    }
    output
}
#[test]
fn adjusts_only_rehearsal_and_screen_audio() {
    let audio = "m=audio 9 UDP/TLS/RTP/SAVPF 112\r\na=rtpmap:112 opus/48000/2\r\na=fmtp:112 minptime=10;stereo=0\r\na=ptime:20\r\n";
    let original = format!("v=0\r\n{audio}{audio}m=video 9\r\nm=video 9\r\n{audio}");
    let out = tune(&original);
    assert!(out.starts_with(&format!("v=0\r\n{audio}")));
    assert_eq!(out.matches("maxaveragebitrate=256000").count(), 2);
    assert_eq!(out.matches("a=ptime:10").count(), 1);
    assert_eq!(out.matches("a=ptime:20").count(), 2);
    assert_eq!(out, tune(&out));
}
