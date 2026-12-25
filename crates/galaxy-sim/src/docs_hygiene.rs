//! Documentation hygiene checks run by the Rust test suite.
//!
//! These tests keep key documented inventory counts and limits tied to the single-source Rust
//! constants and generated metadata, and catch broken relative Markdown links or references to
//! removed `npm run` scripts. They run as part of `cargo test --workspace` / `npm run test:rust`.

use std::fs;
use std::path::PathBuf;

use crate::content::scenes::default_scene_id;
use crate::content::{all_scene_summaries, hud_metadata};
use crate::sim::bridge::{
    BLOOM_STRENGTH_DECIMALS, BLOOM_STRENGTH_MAX, BLOOM_STRENGTH_MIN, BLOOM_STRENGTH_STEP,
    DEFAULT_BLOOM_STRENGTH, DEFAULT_PAUSED, DEFAULT_SHOW_ORBITS, DEFAULT_TIME_SCALE,
    TIME_SCALE_DECIMALS, TIME_SCALE_MAX, TIME_SCALE_MIN, TIME_SCALE_STEP, ZoomPreset,
    quality_metadata, zoom_preset_summaries,
};
use crate::sim::quality::{
    ADAPTIVE_BUDGET_MS, COARSE_POINTER_QUALITY_TIER, DEFAULT_QUALITY_TIER, QUALITY_PERSISTENCE_KEY,
    QualityTier,
};
use crate::sim::scale::{
    GALAXY_PRESET_ALT_RADII, GAS_GIANT_SURFACE_PRESET_ALT_RADII, HANDOFF_END_AU, HANDOFF_START_AU,
    MAX_ALT_RADII, MIN_ALT_RADII, ORBIT_PRESET_ALT_RADII, README_GALAXY_REACH_LY,
    SURFACE_PRESET_ALT_RADII, SYSTEM_PRESET_ALT_RADII,
};
use crate::sim::time::{
    MAX_FRAME_DT_SECONDS, MAX_TIME_SCALE, SIM_RATE_GRID, SIM_TIME_WRAP_SECONDS,
    VISUAL_TIME_WRAP_SECONDS,
};
use crate::sim::universe::{DEEP_SKY_STAR_COUNT, GALAXY_NEBULA_COUNT, GALAXY_STAR_COUNT};
use crate::test_universe;

const DOC_FILES: &[&str] = &[
    "README.md",
    "CONTRIBUTING.md",
    "docs/accessibility.md",
    "docs/architecture.md",
    "docs/how-rust-and-typescript-work-together.md",
    "docs/rust-engine-module-map.md",
    "docs/shaders.md",
    "docs/quality.md",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_repo_file(relative_path: &str) -> String {
    let path = repo_root().join(relative_path);
    fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn format_integer(value: usize) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

fn format_number(value: f64) -> String {
    if (value - value.trunc()).abs() < 1e-9 {
        format_integer(value as usize)
    } else {
        value.to_string()
    }
}

fn format_with_decimals(value: f64, decimals: u8) -> String {
    format!("{value:.precision$}", precision = usize::from(decimals))
}

fn assert_contains(haystack: &str, needle: &str, document: &str, hint: &str) {
    assert!(
        haystack.contains(needle),
        "{document} is missing the documented phrase `{needle}` ({hint})"
    );
}

#[test]
fn documented_inventory_and_limits_match_source_constants() {
    let universe = test_universe();
    let systems = universe.systems.len();
    let worlds: usize = universe
        .systems
        .iter()
        .map(|system| system.planets.len())
        .sum();
    let scenes = all_scene_summaries().len();
    let zoom_presets = zoom_preset_summaries().len();
    let metadata = hud_metadata();

    // The inventory phrases below must be backed by the real populated universe and metadata.
    assert_eq!(universe.stars.len(), GALAXY_STAR_COUNT + systems);
    assert_eq!(universe.nebulae.len(), GALAXY_NEBULA_COUNT);
    assert_eq!(universe.background_stars.len(), DEEP_SKY_STAR_COUNT);
    assert_eq!(zoom_presets, ZoomPreset::ALL.len());
    assert_eq!(TIME_SCALE_MAX, MAX_TIME_SCALE);
    assert_eq!(TIME_SCALE_MIN, metadata.time_scale.min);
    assert_eq!(TIME_SCALE_MAX, metadata.time_scale.max);
    assert_eq!(TIME_SCALE_STEP, metadata.time_scale.step);
    assert_eq!(DEFAULT_TIME_SCALE, metadata.time_scale.default_value);
    assert_eq!(TIME_SCALE_DECIMALS, metadata.time_scale.decimals);
    assert_eq!(BLOOM_STRENGTH_MIN, metadata.bloom_strength.min);
    assert_eq!(BLOOM_STRENGTH_MAX, metadata.bloom_strength.max);
    assert_eq!(BLOOM_STRENGTH_STEP, metadata.bloom_strength.step);
    assert_eq!(
        DEFAULT_BLOOM_STRENGTH,
        metadata.bloom_strength.default_value
    );
    assert_eq!(BLOOM_STRENGTH_DECIMALS, metadata.bloom_strength.decimals);
    assert_eq!(metadata.initial_paused, DEFAULT_PAUSED);
    assert_eq!(metadata.initial_show_orbits, DEFAULT_SHOW_ORBITS);
    assert_eq!(metadata.initial_scene_id, default_scene_id());
    assert_eq!(metadata.quality, quality_metadata());
    assert_eq!(metadata.quality.default_tier, DEFAULT_QUALITY_TIER);
    assert_eq!(
        metadata.quality.coarse_pointer_tier,
        COARSE_POINTER_QUALITY_TIER
    );
    assert_eq!(metadata.quality.storage_key, QUALITY_PERSISTENCE_KEY);
    assert_eq!(metadata.quality.tiers.len(), QualityTier::ALL.len());

    let readme = normalize_whitespace(&read_repo_file("README.md"));
    let architecture = normalize_whitespace(&read_repo_file("docs/architecture.md"));
    let quality_doc = normalize_whitespace(&read_repo_file("docs/quality.md"));
    let guide = normalize_whitespace(&read_repo_file(
        "docs/how-rust-and-typescript-work-together.md",
    ));
    assert_contains(
        &quality_doc,
        QUALITY_PERSISTENCE_KEY,
        "docs/quality.md",
        "document the single-source quality persistence key",
    );
    assert_contains(
        &quality_doc,
        &format!("ADAPTIVE_BUDGET_MS = {}", format_number(ADAPTIVE_BUDGET_MS)),
        "docs/quality.md",
        "document the single-source adaptive frame budget",
    );
    for tier in QualityTier::ALL {
        assert_contains(
            &quality_doc,
            tier.label(),
            "docs/quality.md",
            "document every quality tier label",
        );
    }
    assert_contains(
        &readme,
        "docs/quality.md",
        "README.md",
        "link the quality tiers/adaptive scaling documentation",
    );

    let readme_inventory = format!(
        "{} procedural galaxy stars plus {} hero-system landmark stars ({} galaxy points), {} nebulae, {} deep-sky stars, and {} curated star systems with {} worlds",
        format_integer(GALAXY_STAR_COUNT),
        format_integer(systems),
        format_integer(universe.stars.len()),
        format_integer(GALAXY_NEBULA_COUNT),
        format_integer(DEEP_SKY_STAR_COUNT),
        format_integer(systems),
        format_integer(worlds),
    );
    assert_contains(
        &readme,
        &readme_inventory,
        "README.md",
        "update the Highlights inventory when stars/systems/worlds change",
    );
    assert_contains(
        &readme,
        &format!("& {scenes} Curated Flyovers"),
        "README.md",
        "update the cinematic count when scenes change",
    );

    assert_contains(
        &guide,
        &format!(
            "{} procedural galaxy stars plus {} hero-system landmark stars",
            format_integer(GALAXY_STAR_COUNT),
            format_integer(systems)
        ),
        "docs/how-rust-and-typescript-work-together.md",
        "keep the hobbyist guide inventory aligned with README/architecture",
    );
    assert_contains(
        &guide,
        "content/catalog.toml",
        "docs/how-rust-and-typescript-work-together.md",
        "world-editing instructions must point at the declarative catalog",
    );

    assert_contains(
        &architecture,
        &format!("**{systems} curated star systems** containing **{worlds} worlds**"),
        "docs/architecture.md",
        "update the verified inventory when catalog systems/worlds change",
    );
    assert_contains(
        &architecture,
        &format!(
            "**{} procedural galaxy stars** plus **{} hero-system landmark stars** (**{} galaxy star points**)",
            format_integer(GALAXY_STAR_COUNT),
            format_integer(systems),
            format_integer(universe.stars.len()),
        ),
        "docs/architecture.md",
        "update the verified inventory when galaxy generation counts change",
    );
    assert_contains(
        &architecture,
        &format!("**{} nebulae**", format_integer(GALAXY_NEBULA_COUNT)),
        "docs/architecture.md",
        "update the verified inventory when nebula counts change",
    );
    assert_contains(
        &architecture,
        &format!(
            "**{} deep-sky background stars**",
            format_integer(DEEP_SKY_STAR_COUNT)
        ),
        "docs/architecture.md",
        "update the verified inventory when deep-sky counts change",
    );
    assert_contains(
        &architecture,
        &format!("**{scenes} cinematic scenes** and **{zoom_presets} scale/zoom presets**"),
        "docs/architecture.md",
        "update the verified inventory when scene or preset metadata changes",
    );
    assert_contains(
        &architecture,
        "content/catalog.toml",
        "docs/architecture.md",
        "document the declarative catalog pipeline",
    );

    let time = &metadata.time_scale;
    let bloom = &metadata.bloom_strength;
    let hud_metadata_phrase = format!(
        "`World Time Scale`: `{}–{}{}` (default `{}{}`, step `{}{}`); `HDR Bloom Intensity`: `{}–{}{}` (default `{}{}`, step `{}{}`).",
        format_number(time.min),
        format_number(time.max),
        time.suffix,
        format_with_decimals(time.default_value, time.decimals),
        time.suffix,
        format_number(time.step),
        time.suffix,
        format_number(bloom.min),
        format_number(bloom.max),
        bloom.suffix,
        format_with_decimals(bloom.default_value, bloom.decimals),
        bloom.suffix,
        format_number(bloom.step),
        bloom.suffix,
    );
    let defaults_phrase = format!(
        "paused = {DEFAULT_PAUSED}, show_orbits = {DEFAULT_SHOW_ORBITS}, time_scale = {}, bloom_strength = {}, and selected_scene_id = {}",
        format_with_decimals(DEFAULT_TIME_SCALE, TIME_SCALE_DECIMALS),
        format_with_decimals(DEFAULT_BLOOM_STRENGTH, BLOOM_STRENGTH_DECIMALS),
        default_scene_id()
    );

    let shared_limits = [
        format!(
            "`{}..{}` planet radii",
            format_number(MIN_ALT_RADII),
            format_number(MAX_ALT_RADII)
        ),
        format!(
            "`{}` radii at surface, `{}` for gas giants, `{}` orbit, `{}` system, `{}` galaxy",
            format_number(SURFACE_PRESET_ALT_RADII),
            format_number(GAS_GIANT_SURFACE_PRESET_ALT_RADII),
            format_number(ORBIT_PRESET_ALT_RADII),
            format_number(SYSTEM_PRESET_ALT_RADII),
            format_number(GALAXY_PRESET_ALT_RADII),
        ),
        format!(
            "`{}..{} AU`",
            format_number(HANDOFF_START_AU),
            format_number(HANDOFF_END_AU)
        ),
        format!(
            "2π / {} ≈ {:.2}",
            format_number(SIM_RATE_GRID),
            SIM_TIME_WRAP_SECONDS
        ),
        format!("2π / 0.1 ≈ {:.2}", VISUAL_TIME_WRAP_SECONDS),
        format!("[0, {}]", MAX_FRAME_DT_SECONDS),
        format!("[0, {}]", format_number(MAX_TIME_SCALE)),
        format!(
            "**{} light-years**",
            format_integer(README_GALAXY_REACH_LY as usize)
        ),
    ];
    for phrase in &shared_limits {
        assert_contains(
            &readme,
            phrase,
            "README.md",
            "sync scale/time limits with sim/scale.rs and sim/time.rs constants",
        );
        assert_contains(
            &architecture,
            phrase,
            "docs/architecture.md",
            "sync scale/time limits with sim/scale.rs and sim/time.rs constants",
        );
    }

    assert_contains(
        &readme,
        &hud_metadata_phrase,
        "README.md",
        "sync HUD slider metadata with sim/bridge.rs limits/defaults and get_hud_metadata()",
    );
    assert_contains(
        &architecture,
        &hud_metadata_phrase,
        "docs/architecture.md",
        "sync HUD slider metadata with sim/bridge.rs limits/defaults and get_hud_metadata()",
    );
    assert_contains(
        &architecture,
        &defaults_phrase,
        "docs/architecture.md",
        "sync initial HUD/engine defaults with sim/bridge.rs constants",
    );
}

fn value_after<'a>(text: &'a str, marker: &str) -> &'a str {
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("missing `{marker}` in pinned configuration"))
        + marker.len();
    let rest = &text[start..];
    let end = rest
        .find(|ch: char| ch == '"' || ch.is_whitespace() || ch == ',' || ch == '\n')
        .unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn documented_toolchain_pins_match_source_metadata() {
    let rust_toolchain = read_repo_file("rust-toolchain.toml");
    let package_json = read_repo_file("package.json");
    let action = read_repo_file(".github/actions/setup-toolchain/action.yml");
    let rust_channel = value_after(&rust_toolchain, "channel = \"");
    let npm_version = value_after(&package_json, "\"packageManager\": \"npm@");
    let wasm_pack_version = value_after(&action, "wasm-pack@");

    let documents = [
        (
            "README.md",
            normalize_whitespace(&read_repo_file("README.md")),
        ),
        (
            "CONTRIBUTING.md",
            normalize_whitespace(&read_repo_file("CONTRIBUTING.md")),
        ),
        (
            "docs/architecture.md",
            normalize_whitespace(&read_repo_file("docs/architecture.md")),
        ),
    ];
    for (document, content) in &documents {
        assert_contains(
            content,
            rust_channel,
            document,
            "document the pinned Rust channel from rust-toolchain.toml",
        );
        assert_contains(
            content,
            wasm_pack_version,
            document,
            "document the pinned wasm-pack version from setup-toolchain/action.yml",
        );
        assert_contains(
            content,
            npm_version,
            document,
            "document the pinned npm version from package.json packageManager",
        );
    }

    let root = repo_root();
    assert!(
        root.join("scripts/ensure-wasm.mjs").exists(),
        "missing missing-WASM guard script"
    );
}

fn npm_script_names(package_json: &str) -> Vec<String> {
    let mut scripts = Vec::new();
    let mut in_scripts = false;
    for line in package_json.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("\"scripts\"") {
            in_scripts = true;
            continue;
        }
        if in_scripts {
            if trimmed.starts_with('}') {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix('"')
                && let Some((name, _)) = rest.split_once("\":")
            {
                scripts.push(name.to_string());
            }
        }
    }
    scripts
}

#[test]
fn documented_links_and_npm_commands_are_valid() {
    let root = repo_root();
    let scripts = npm_script_names(&read_repo_file("package.json"));
    assert!(
        scripts.iter().any(|name| name == "wasm:build"),
        "failed to parse npm scripts from package.json"
    );
    assert!(
        scripts.iter().any(|name| name == "ensure:wasm"),
        "missing ensure:wasm script in package.json"
    );
    assert!(
        repo_root().join("scripts/ensure-wasm.mjs").exists(),
        "missing scripts/ensure-wasm.mjs for the ensure:wasm script"
    );

    for relative_path in DOC_FILES {
        let content = read_repo_file(relative_path);
        let document_dir = root
            .join(relative_path)
            .parent()
            .expect("document path has a parent")
            .to_path_buf();

        for (marker_index, _) in content.match_indices("](") {
            let after_marker = &content[marker_index + 2..];
            let end = after_marker
                .find(')')
                .unwrap_or_else(|| panic!("unterminated Markdown link in {relative_path}"));
            let raw_target = after_marker[..end].trim();
            if raw_target.is_empty() || raw_target.starts_with('#') {
                continue;
            }
            let target = raw_target
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches(|ch| ch == '<' || ch == '>');
            if target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let path_part = target.split('#').next().unwrap_or_default();
            let resolved = if let Some(root_relative) = path_part.strip_prefix('/') {
                root.join(root_relative)
            } else {
                document_dir.join(path_part)
            };
            assert!(
                resolved.exists(),
                "broken relative link `{target}` in {relative_path} (resolved to {})",
                resolved.display()
            );
        }

        for (marker_index, _) in content.match_indices("npm run ") {
            let after_marker = &content[marker_index + "npm run ".len()..];
            let script = after_marker
                .split(|ch: char| {
                    ch.is_whitespace()
                        || matches!(ch, '`' | ')' | '(' | ',' | ';' | '"' | '\'' | '.')
                })
                .next()
                .unwrap_or_default();
            assert!(
                !script.is_empty(),
                "empty `npm run` reference in {relative_path}"
            );
            assert!(
                scripts.iter().any(|name| name == script),
                "documented `npm run {script}` in {relative_path} is missing from package.json scripts"
            );
        }
    }
}
