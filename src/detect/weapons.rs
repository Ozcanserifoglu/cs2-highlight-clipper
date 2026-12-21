//! Weapon facts the detector needs.

/// Max running speed with the weapon out (units/s), from CS2 weapon data.
/// Unknown weapons fall back to 230.
pub fn max_speed(weapon: &str) -> f32 {
    match strip(weapon) {
        "knife" | "knife_t" | "bayonet" => 250.0,
        "glock" | "hkp2000" | "usp_silencer" | "p250" | "fiveseven" | "tec9" | "cz75a"
        | "elite" => 240.0,
        "deagle" | "revolver" => 230.0,
        "mac10" | "mp9" | "bizon" | "mp5sd" => 240.0,
        "mp7" | "ump45" | "p90" => 230.0,
        "famas" | "m4a1" | "m4a1_silencer" | "aug" => 220.0,
        "galilar" | "ak47" => 215.0,
        "sg556" => 210.0,
        "ssg08" => 230.0,
        "awp" => 200.0,
        "g3sg1" | "scar20" => 215.0,
        "nova" | "xm1014" | "mag7" | "sawedoff" => 220.0,
        "m249" | "negev" => 195.0,
        _ => 230.0,
    }
}

/// Weapons whose kills can be a "peek" clip (guns only).
pub fn is_gun(weapon: &str) -> bool {
    let w = strip(weapon);
    !(w.starts_with("knife")
        || w == "bayonet"
        || w.contains("grenade")
        || matches!(
            w,
            "inferno"
                | "molotov"
                | "incgrenade"
                | "flashbang"
                | "decoy"
                | "taser"
                | "world"
                | "planted_c4"
                | ""
        )
        || w.starts_with("prop_"))
}

pub fn is_sniper(weapon: &str) -> bool {
    matches!(strip(weapon), "awp" | "ssg08" | "g3sg1" | "scar20")
}

fn strip(w: &str) -> &str {
    w.strip_prefix("weapon_").unwrap_or(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guns_and_not_guns() {
        assert!(is_gun("ak47"));
        assert!(is_gun("weapon_usp_silencer"));
        assert!(!is_gun("knife_t"));
        assert!(!is_gun("hegrenade"));
        assert!(!is_gun("inferno"));
        assert!(!is_gun("taser"));
    }

    #[test]
    fn speeds() {
        assert_eq!(max_speed("ak47"), 215.0);
        assert_eq!(max_speed("weapon_awp"), 200.0);
        assert_eq!(max_speed("something_new"), 230.0);
    }
}
