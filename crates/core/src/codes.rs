//! hreflang codes: an ISO 639-1 language, optionally a four-letter script, optionally an ISO 3166-1
//! alpha-2 region or a three-digit UN M.49 region (e.g. `es-419`), joined by `-`; or `x-default`.

const LANGUAGES: &str = "aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es et eu \
fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv ka kg ki kj kk kl km kn ko kr ks ku kv kw ky \
la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd \
se sg si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu";

const REGIONS: &str = "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG \
CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU \
GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG \
MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW \
SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU \
WF WS YE YT ZA ZM ZW";

/// Whether `code` is a valid hreflang value (case doesn't matter).
pub fn valid_hreflang(code: &str) -> bool {
    let code = code.trim();
    if code.eq_ignore_ascii_case("x-default") {
        return true;
    }
    let parts: Vec<&str> = code.split('-').collect();
    let lang_ok = |p: &str| p.len() == 2 && LANGUAGES.split(' ').any(|l| l.eq_ignore_ascii_case(p));
    let region_ok = |p: &str| {
        (p.len() == 2 && REGIONS.split(' ').any(|r| r.eq_ignore_ascii_case(p)))
            || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
    };
    let script_ok = |p: &str| p.len() == 4 && p.chars().all(|c| c.is_ascii_alphabetic());
    match parts.as_slice() {
        [l] => lang_ok(l),
        [l, x] => lang_ok(l) && (region_ok(x) || script_ok(x)),
        [l, s, r] => lang_ok(l) && script_ok(s) && region_ok(r),
        _ => false,
    }
}

/// The language part of a code or `lang` attribute, lower-cased (`en-GB` → `en`).
pub fn language_of(code: &str) -> String {
    code.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_must_be_real_country_codes() {
        assert!(valid_hreflang("en-GB") && valid_hreflang("zh-Hant-TW") && valid_hreflang("x-default") && valid_hreflang("de"));
        assert!(!valid_hreflang("en-UK") && !valid_hreflang("en_GB") && !valid_hreflang("english"));
    }

    #[test]
    fn numeric_regions_are_valid() {
        assert!(valid_hreflang("es-419") && valid_hreflang("zh-Hant-419"));
        assert!(!valid_hreflang("es-41") && !valid_hreflang("es-4190"));
    }
}
