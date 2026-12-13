use serde::Serialize;

use super::{connector, host_matches, host_of, market};
use crate::core::platform_optout::is_opted_out;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CourseUrlMatch {
    pub id: String,
    pub name: String,
    pub login_url: Option<String>,
    pub is_course: bool,
}

struct KnownCoursePlatform {
    id: &'static str,
    name: &'static str,
    domains: &'static [&'static str],
    login_url: Option<&'static str>,
    auth_cookies: &'static [&'static str],
}

const KNOWN_COURSE_PLATFORMS: &[KnownCoursePlatform] = &[
    KnownCoursePlatform {
        id: "udemy",
        name: "Udemy",
        domains: &["udemy.com"],
        login_url: Some("https://www.udemy.com/join/passwordless-auth/"),
        auth_cookies: &[
            "access_token",
            "dj_session_id",
            "client_id",
            "ud_cache_user",
        ],
    },
    KnownCoursePlatform {
        id: "hotmart",
        name: "Hotmart",
        domains: &["hotmart.com"],
        login_url: Some("https://consumer.hotmart.com/"),
        auth_cookies: &["hmSession", "hotmart_session", "JSESSIONID"],
    },
    KnownCoursePlatform {
        id: "courseflix",
        name: "CourseFlix",
        domains: &["courseflix.net"],
        login_url: Some("https://courseflix.net/login"),
        auth_cookies: &["session", "connect.sid", "token", "cf_session"],
    },
    KnownCoursePlatform {
        id: "branas",
        name: "Branas",
        domains: &["branas.io"],
        login_url: Some("https://app.branas.io/"),
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "100tasks",
        name: "100Tasks",
        domains: &["100tasks.com"],
        login_url: Some("https://100tasks.com/"),
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "entregadigital",
        name: "Entrega Digital",
        domains: &["entregadigital.app.br"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "fisicacomrenatobrito",
        name: "Física com Renato Brito",
        domains: &["fisicacomrenatobrito.com.br"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "i9educacao",
        name: "i9 Educação",
        domains: &["i9educacao.edu.br"],
        login_url: Some("https://i9educacao.edu.br/auth/login"),
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "ggcheckout",
        name: "GGCheckout",
        domains: &["ggcheckout.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "tle-eliminators",
        name: "TLE Eliminators",
        domains: &["tle-eliminators.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "teachable",
        name: "Teachable",
        domains: &["teachable.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "thinkific",
        name: "Thinkific",
        domains: &["thinkific.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "kajabi",
        name: "Kajabi",
        domains: &["kajabi.com", "mykajabi.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "skool",
        name: "Skool",
        domains: &["skool.com"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "rocketseat",
        name: "Rocketseat",
        domains: &["rocketseat.com.br"],
        login_url: None,
        auth_cookies: &[],
    },
    KnownCoursePlatform {
        id: "coursera",
        name: "Coursera",
        domains: &["coursera.org"],
        login_url: None,
        auth_cookies: &[],
    },
];

fn normalize_url(url: &str) -> Option<String> {
    let raw = url.trim();
    if raw.is_empty() {
        return None;
    }
    let normalized = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let parsed = url::Url::parse(&normalized).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    Some(normalized)
}

pub fn detect_course_url(url: &str) -> Option<CourseUrlMatch> {
    let normalized = normalize_url(url)?;
    if is_opted_out(&normalized) {
        return None;
    }
    let host = host_of(&normalized)?;

    if let Some(conn) = connector::find_for(&normalized) {
        let is_course = conn.manifest.category.eq_ignore_ascii_case("courses")
            || KNOWN_COURSE_PLATFORMS
                .iter()
                .any(|p| p.id == conn.manifest.id);
        if is_course {
            return Some(CourseUrlMatch {
                id: conn.manifest.id.clone(),
                name: conn.manifest.name.clone(),
                login_url: conn.manifest.login_url(),
                is_course: true,
            });
        }
    }

    for conn in connector::list() {
        if conn.manifest.category.eq_ignore_ascii_case("courses")
            && conn.manifest.domains.iter().any(|d| host_matches(&host, d))
        {
            return Some(CourseUrlMatch {
                id: conn.manifest.id.clone(),
                name: conn.manifest.name.clone(),
                login_url: conn.manifest.login_url(),
                is_course: true,
            });
        }
    }

    if let Some(p) = KNOWN_COURSE_PLATFORMS
        .iter()
        .find(|p| p.domains.iter().any(|d| host_matches(&host, d)))
    {
        return Some(CourseUrlMatch {
            id: p.id.to_string(),
            name: p.name.to_string(),
            login_url: p.login_url.map(str::to_string),
            is_course: true,
        });
    }

    for entry in market::cached_catalog_entries() {
        if entry.category.eq_ignore_ascii_case("courses")
            && entry.domains.iter().any(|d| host_matches(&host, d))
        {
            return Some(CourseUrlMatch {
                id: entry.id,
                name: entry.name,
                login_url: entry.login.map(|l| l.url),
                is_course: true,
            });
        }
    }

    None
}

pub fn known_course_by_id(id: &str) -> Option<CourseUrlMatch> {
    let id_lower = id.trim().to_ascii_lowercase();
    KNOWN_COURSE_PLATFORMS
        .iter()
        .find(|p| p.id == id_lower)
        .map(|p| CourseUrlMatch {
            id: p.id.to_string(),
            name: p.name.to_string(),
            login_url: p.login_url.map(str::to_string),
            is_course: true,
        })
}

pub fn auth_domains_for_connector(connector_id: &str) -> Vec<String> {
    let id = connector_id.trim().to_ascii_lowercase();
    let mut domains = Vec::new();
    if let Some(conn) = connector::find_by_id(&id) {
        for d in conn.manifest.domains {
            let clean = d
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if !clean.is_empty() && !domains.contains(&clean) {
                domains.push(clean);
            }
        }
    }
    if let Some(p) = KNOWN_COURSE_PLATFORMS.iter().find(|p| p.id == id) {
        for d in p.domains {
            let clean = d.to_string();
            if !domains.contains(&clean) {
                domains.push(clean);
            }
        }
    }
    if id == "udemy" && !domains.iter().any(|d| d == "www.udemy.com") {
        domains.push("www.udemy.com".to_string());
    }
    domains
}

pub fn auth_cookie_names_for_connector(connector_id: &str) -> &'static [&'static str] {
    let id = connector_id.trim();
    KNOWN_COURSE_PLATFORMS
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(id))
        .map(|p| p.auth_cookies)
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_udemy_variants_and_business_subdomains() {
        for url in [
            "https://udemy.com/course/rust/",
            "https://www.udemy.com/course/rust/learn/lecture/1",
            "https://acme.udemy.com/course/internal/",
            "https://www.udemy.com/home/my-courses/learning/",
            "https://www.udemy.com/course-dashboard-redirect/?course_id=123",
            "udemy.com/course/rust/",
        ] {
            let hit = detect_course_url(url).unwrap_or_else(|| panic!("missed {url}"));
            assert_eq!(hit.id, "udemy");
            assert!(hit.is_course);
            assert!(hit.login_url.is_some());
        }
    }

    #[test]
    fn detects_hotmart_courseflix_and_known_lms_hosts() {
        assert_eq!(
            detect_course_url("https://escola.club.hotmart.com/lesson/1")
                .unwrap()
                .id,
            "hotmart"
        );
        assert_eq!(
            detect_course_url("https://consumer.hotmart.com/")
                .unwrap()
                .id,
            "hotmart"
        );
        assert_eq!(
            detect_course_url("https://www.courseflix.net/course/rust")
                .unwrap()
                .id,
            "courseflix"
        );
        assert_eq!(
            detect_course_url("https://academy.teachable.com/courses/1")
                .unwrap()
                .id,
            "teachable"
        );
        for url in [
            "https://i9educacao.edu.br/student-panel",
            "https://i9educacao.edu.br/watch-course/direito/123e4567-e89b-12d3-a456-426614174000",
            "https://www.i9educacao.edu.br/auth/login",
        ] {
            let hit = detect_course_url(url).unwrap_or_else(|| panic!("missed {url}"));
            assert_eq!(hit.id, "i9educacao");
            assert!(hit.is_course);
            assert_eq!(
                hit.login_url.as_deref(),
                Some("https://i9educacao.edu.br/auth/login")
            );
        }
    }

    #[test]
    fn ignores_opted_out_and_non_course_urls() {
        assert!(detect_course_url("https://dashboard.kiwify.com.br/course/1").is_none());
        assert!(detect_course_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").is_none());
        assert!(detect_course_url("https://example.com/blog/post").is_none());
        assert!(detect_course_url("not a url").is_none());
    }

    #[test]
    fn auth_cookie_hints_cover_udemy_and_hotmart() {
        assert!(auth_cookie_names_for_connector("udemy").contains(&"access_token"));
        assert!(auth_cookie_names_for_connector("udemy").contains(&"dj_session_id"));
        assert!(auth_domains_for_connector("udemy").contains(&"udemy.com".to_string()));
        assert!(auth_domains_for_connector("hotmart").contains(&"hotmart.com".to_string()));
    }
}
