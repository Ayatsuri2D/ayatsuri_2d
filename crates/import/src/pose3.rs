// pose3.json in, PoseRig out. The layout follows the published Cubism
// pose3.json schema: mutually exclusive part groups with optional fade time
// and linked parts. Files are hostile input, so every number is sanitized
// and every count capped.

use ayatsuri_format::model::{PoseGroup, PosePart, PoseRig};
use serde::Deserialize;

use crate::ImportError;

const MAX_GROUPS: usize = 1024;
const MAX_PER_GROUP: usize = 512;
const MAX_LINKS: usize = 512;
const DEFAULT_FADE_IN_TIME: f32 = 0.5;

#[derive(Deserialize)]
struct File {
    #[serde(rename = "FadeInTime", default)]
    fade_in_time: Option<f32>,
    #[serde(rename = "Groups", default)]
    groups: Vec<Vec<Entry>>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Link", default)]
    link: Vec<String>,
}

fn sanitize_fade(v: Option<f32>) -> f32 {
    match v {
        Some(x) if x.is_finite() => x.clamp(0.0, 60.0),
        _ => DEFAULT_FADE_IN_TIME,
    }
}

/// Parse a pose3.json file into the native pose rig.
pub fn from_pose3(bytes: &[u8]) -> Result<PoseRig, ImportError> {
    let file: File = serde_json::from_slice(bytes).map_err(|e| ImportError::Pose(e.to_string()))?;
    let fade_in_time = sanitize_fade(file.fade_in_time);
    let groups = file
        .groups
        .into_iter()
        .take(MAX_GROUPS)
        .filter_map(|entries| {
            let parts: Vec<PosePart> = entries
                .into_iter()
                .take(MAX_PER_GROUP)
                .filter(|e| !e.id.is_empty())
                .map(|e| PosePart { id: e.id, link: e.link.into_iter().take(MAX_LINKS).collect() })
                .collect();
            (!parts.is_empty()).then_some(PoseGroup { parts })
        })
        .collect();
    Ok(PoseRig { fade_in_time, groups })
}

/// Serialize a pose rig back to pose3.json, matching Cubism's formatting.
pub fn to_pose3(rig: &PoseRig) -> Vec<u8> {
    use serde_json::json;
    let groups: Vec<_> = rig
        .groups
        .iter()
        .map(|g| g.parts.iter().map(|p| json!({ "Id": p.id, "Link": p.link })).collect::<Vec<_>>())
        .collect();
    let doc = json!({
        "Type": "Live2D Pose",
        "FadeInTime": sanitize_fade(Some(rig.fade_in_time)),
        "Groups": groups,
    });
    crate::physics3::cubism_json(&doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_without_fade_in_time_and_defaults_to_half_second() {
        let src = br#"{
            "Type": "Live2D Pose",
            "Groups": [
                [
                    { "Id": "PartArmA", "Link": [] },
                    { "Id": "PartArmB", "Link": ["PartSleeveB"] }
                ]
            ]
        }"#;
        let rig = from_pose3(src).unwrap();
        assert!((rig.fade_in_time - 0.5).abs() < 1e-6);
        assert_eq!(rig.groups.len(), 1);
        assert_eq!(rig.groups[0].parts.len(), 2);
        assert_eq!(rig.groups[0].parts[1].link, vec!["PartSleeveB"]);
    }

    #[test]
    fn round_trips_with_custom_fade_in_time() {
        let rig = PoseRig {
            fade_in_time: 0.25,
            groups: vec![PoseGroup {
                parts: vec![
                    PosePart { id: "PartA".into(), link: vec!["LinkA".into()] },
                    PosePart { id: "PartB".into(), link: Vec::new() },
                ],
            }],
        };
        let bytes = to_pose3(&rig);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"Type\": \"Live2D Pose\""), "{text}");
        assert!(text.contains("\"FadeInTime\": 0.25"), "{text}");
        let back = from_pose3(&bytes).unwrap();
        assert_eq!(back, rig);
    }

    #[test]
    fn rejects_invalid_json_and_caps_counts() {
        assert!(from_pose3(b"{not valid").is_err());
        let mut entries = Vec::new();
        for i in 0..(MAX_PER_GROUP + 50) {
            entries.push(serde_json::json!({ "Id": format!("P{i}"), "Link": [] }));
        }
        let raw = serde_json::to_vec(&serde_json::json!({
            "Type": "Live2D Pose",
            "FadeInTime": 999.0,
            "Groups": [entries]
        }))
        .unwrap();
        let rig = from_pose3(&raw).unwrap();
        assert_eq!(rig.fade_in_time, 60.0);
        assert_eq!(rig.groups[0].parts.len(), MAX_PER_GROUP);
    }
}
