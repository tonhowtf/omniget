use serde_json::{json, Map, Value};

const MAX_BRAND_BYTES: usize = 1_500_000;
const MAX_NAME: usize = 80;

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn slug_of(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in unicode_fold(name).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let trimmed: String = out.trim_end_matches('-').chars().take(48).collect();
    let trimmed = trimmed.trim_end_matches('-').to_string();
    if trimmed.is_empty() {
        "marca".to_string()
    } else {
        trimmed
    }
}

fn unicode_fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            other => other,
        })
        .collect()
}

// WHY: same shape and defaults as blueperiod's novaBrand (src/lib/brandkit.ts), so both apps read the same file.
pub fn new_brand(name: &str) -> Value {
    let year = chrono::Utc::now().format("%Y");
    let t = now_iso();
    json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "slug": slug_of(name),
        "nome": name,
        "subtitulo": "",
        "grupo": "Própria",
        "padrao": false,
        "estrategia": {
            "proposito": "", "visao": "", "valores": [], "posicionamento": "", "territorio": "",
            "inimigoComum": "", "icp": "", "propostaValor": "", "concorrentes": []
        },
        "verbal": {
            "tagline": "", "pitch": "", "bio": "", "tomDeVoz": "", "pilares": [],
            "palavrasUsar": [], "palavrasEvitar": [], "manifesto": ""
        },
        "visual": {
            "arroba": "",
            "direitos": format!("© {year}"),
            "cores": { "fundo": "#f5f5f7", "texto": "#17181c", "destaque": "#0a66ff", "secundaria": "#ff5a3c", "neutra": "#5a5f6b" },
            "coresExtras": [],
            "raio": "discreto",
            "fontes": { "titulo": "Bricolage Grotesque", "corpo": "Geist", "detalhe": "Geist Mono" },
            "verificado": false,
            "direcaoArte": "",
            "fazerVisual": [],
            "evitarVisual": [],
            "ativos": {},
            "moodboard": [],
            "motion": { "ritmo": "normal", "personalidade": "Editorial e direto", "notas": "" }
        },
        "personalidades": [],
        "salvos": [],
        "criado": t,
        "alterado": t
    })
}

fn merge_into(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge_into(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

fn is_hex(s: &str) -> bool {
    let h = s.strip_prefix('#').unwrap_or("");
    (h.len() == 6 || h.len() == 3) && h.chars().all(|c| c.is_ascii_hexdigit())
}

fn check(brand: &Value) -> Result<(), String> {
    let name = brand["nome"].as_str().unwrap_or("").trim();
    if name.is_empty() {
        return Err("The brand needs a name.".to_string());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!(
            "The brand name can have up to {MAX_NAME} characters."
        ));
    }
    if let Some(colors) = brand["visual"]["cores"].as_object() {
        for (role, v) in colors {
            let ok = v.as_str().is_some_and(is_hex);
            if !ok {
                return Err(format!(
                    "The {role} color must be a hex value like #0a66ff."
                ));
            }
        }
    }
    let size = serde_json::to_vec(brand)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    if size > MAX_BRAND_BYTES {
        return Err(
            "The brand is larger than 1.5 MB. Use a smaller logo or avatar image.".to_string(),
        );
    }
    Ok(())
}

fn brands_mut(file: &mut Value) -> &mut Vec<Value> {
    if !file["brands"].is_array() {
        file["brands"] = json!([]);
    }
    file["brands"].as_array_mut().expect("brands is an array")
}

pub(crate) fn fix_default(brands: &mut [Value], keep: Option<&str>) {
    if let Some(id) = keep {
        for b in brands.iter_mut() {
            let mine = b["id"].as_str() == Some(id);
            b["padrao"] = Value::Bool(mine);
        }
    }
    if !brands.is_empty() && !brands.iter().any(|b| b["padrao"].as_bool() == Some(true)) {
        brands[0]["padrao"] = Value::Bool(true);
    }
}

pub fn upsert(file: &mut Value, patch: &Value) -> Result<Value, String> {
    let patch = patch
        .as_object()
        .ok_or_else(|| "Send the brand as a JSON object.".to_string())?;
    let id = patch.get("id").and_then(Value::as_str).map(str::to_string);
    let brands = brands_mut(file);
    let index = id
        .as_deref()
        .and_then(|id| brands.iter().position(|b| b["id"].as_str() == Some(id)));
    let mut brand = match index {
        Some(i) => brands[i].clone(),
        None => {
            let name = patch
                .get("nome")
                .and_then(Value::as_str)
                .unwrap_or("Nova marca");
            let mut fresh = new_brand(name);
            if let Some(id) = &id {
                fresh["id"] = Value::String(id.clone());
            }
            fresh
        }
    };
    let keep_id = brand["id"].clone();
    let keep_created = brand["criado"].clone();
    let mut clean = Map::new();
    for (k, v) in patch {
        if !matches!(
            k.as_str(),
            "id" | "criado" | "alterado" | "slug" | "chaveMcp"
        ) {
            clean.insert(k.clone(), v.clone());
        }
    }
    merge_into(&mut brand, &Value::Object(clean));
    brand["id"] = keep_id;
    brand["criado"] = keep_created;
    if let Some(n) = brand["nome"].as_str().map(|s| s.trim().to_string()) {
        brand["nome"] = Value::String(n);
    }
    brand["slug"] = Value::String(slug_of(brand["nome"].as_str().unwrap_or("")));
    brand["alterado"] = Value::String(now_iso());
    check(&brand)?;
    let wants_default = brand["padrao"].as_bool() == Some(true);
    let id = brand["id"].as_str().unwrap_or_default().to_string();
    match index {
        Some(i) => brands[i] = brand,
        None => brands.insert(0, brand),
    }
    fix_default(brands, wants_default.then_some(id.as_str()));
    Ok(brands
        .iter()
        .find(|b| b["id"].as_str() == Some(id.as_str()))
        .cloned()
        .unwrap_or(Value::Null))
}

pub fn remove(file: &mut Value, id: &str) -> Option<Value> {
    let brands = brands_mut(file);
    let i = brands.iter().position(|b| b["id"].as_str() == Some(id))?;
    let gone = brands.remove(i);
    fix_default(brands, None);
    Some(gone)
}

pub fn find<'a>(file: &'a Value, key: &str) -> Option<&'a Value> {
    file["brands"].as_array()?.iter().find(|b| {
        b["id"].as_str() == Some(key)
            || b["slug"].as_str() == Some(key)
            || b["nome"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(key))
    })
}

pub fn brand_summary(b: &Value) -> Value {
    json!({
        "id": b["id"], "slug": b["slug"], "nome": b["nome"], "subtitulo": b["subtitulo"],
        "grupo": b["grupo"], "padrao": b["padrao"], "alterado": b["alterado"],
        "chaveMcp": b.get("chaveMcp").cloned().unwrap_or(Value::Null),
        "cores": b["visual"]["cores"], "fontes": b["visual"]["fontes"],
        "tagline": b["verbal"]["tagline"]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Value {
        json!({"version": 1, "brands": []})
    }

    #[test]
    fn slug_matches_blueperiod() {
        assert_eq!(slug_of("Verde Norte Soluções"), "verde-norte-solucoes");
        assert_eq!(slug_of("  --  "), "marca");
        assert_eq!(slug_of("Tonho & Cia!"), "tonho-cia");
    }

    #[test]
    fn create_then_patch_keeps_other_fields() {
        let mut f = file();
        let b = upsert(&mut f, &json!({"nome": "Tonho"})).unwrap();
        assert_eq!(b["padrao"], true);
        assert_eq!(b["visual"]["fontes"]["corpo"], "Geist");
        let id = b["id"].as_str().unwrap().to_string();
        let b2 = upsert(&mut f, &json!({"id": id, "visual": {"cores": {"destaque": "#ff0000"}}, "chaveMcp": "bkb_fake"})).unwrap();
        assert_eq!(b2["visual"]["cores"]["destaque"], "#ff0000");
        assert_eq!(b2["visual"]["cores"]["fundo"], "#f5f5f7");
        assert_eq!(b2["nome"], "Tonho");
        assert!(b2.get("chaveMcp").is_none());
        assert_eq!(f["brands"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn only_one_default() {
        let mut f = file();
        upsert(&mut f, &json!({"nome": "A"})).unwrap();
        let b = upsert(&mut f, &json!({"nome": "B", "padrao": true})).unwrap();
        let defaults: Vec<_> = f["brands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["padrao"] == true)
            .collect();
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0]["id"], b["id"]);
        remove(&mut f, b["id"].as_str().unwrap());
        assert_eq!(f["brands"][0]["padrao"], true);
    }

    #[test]
    fn rejects_bad_input() {
        let mut f = file();
        assert!(upsert(&mut f, &json!({"nome": "  "})).is_err());
        assert!(upsert(
            &mut f,
            &json!({"nome": "X", "visual": {"cores": {"fundo": "red"}}})
        )
        .is_err());
        let big = "a".repeat(MAX_BRAND_BYTES + 1);
        assert!(upsert(&mut f, &json!({"nome": "X", "visual": {"logo": big}})).is_err());
        assert!(f["brands"].as_array().unwrap().is_empty());
    }
}
