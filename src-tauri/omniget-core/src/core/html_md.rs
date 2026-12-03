use scraper::{ElementRef, Html, Node, Selector};

pub fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in s.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    let t = out.trim_matches('\n');
    format!("{t}\n")
}

pub fn escape_md(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn longest_run(s: &str, ch: char) -> usize {
    let mut best = 0;
    let mut cur = 0;
    for c in s.chars() {
        if c == ch {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

pub fn code_span(code: &str) -> String {
    let fence = "`".repeat(longest_run(code, '`') + 1);
    let pad = if code.starts_with('`') || code.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{code}{pad}{fence}")
}

pub fn escape_line_start(line: &str) -> String {
    if line.starts_with(['-', '+', '=', '~']) {
        return format!("\\{line}");
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &line[digits..];
        if rest.starts_with(['.', ')']) && (rest.len() == 1 || rest[1..].starts_with(' ')) {
            return format!("{}\\{rest}", &line[..digits]);
        }
    }
    line.to_string()
}

pub fn txt_to_md(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut out = String::new();
    for para in text.split("\n\n") {
        let lines: Vec<String> = para
            .lines()
            .map(|l| escape_md(l.trim_end()))
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(&lines.join("  \n"));
        out.push_str("\n\n");
    }
    tidy(&out)
}

const SKIP: &[&str] = &[
    "script", "style", "head", "noscript", "template", "svg", "iframe", "title",
];
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "header",
    "footer",
    "nav",
    "aside",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "hr",
    "table",
    "figure",
    "figcaption",
    "dl",
    "dt",
    "dd",
    "body",
    "html",
    "form",
    "address",
];

struct Renderer {
    plain: bool,
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

impl Renderer {
    fn inline(&self, el: ElementRef<'_>) -> String {
        let mut out = String::new();
        for child in el.children() {
            match child.value() {
                Node::Text(t) => {
                    let c = collapse(t);
                    if self.plain {
                        out.push_str(&c);
                    } else {
                        out.push_str(&escape_md(&c));
                    }
                }
                Node::Element(_) => {
                    if let Some(e) = ElementRef::wrap(child) {
                        out.push_str(&self.inline_element(e));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn inline_element(&self, el: ElementRef<'_>) -> String {
        let name = el.value().name();
        if SKIP.contains(&name) {
            return String::new();
        }
        let inner = || self.inline(el);
        let wrap = |mark: &str| {
            let s = inner();
            let t = s.trim();
            if self.plain || t.is_empty() {
                s
            } else {
                let lead = if s.starts_with(' ') { " " } else { "" };
                let trail = if s.ends_with(' ') { " " } else { "" };
                format!("{lead}{mark}{t}{mark}{trail}")
            }
        };
        match name {
            "br" => {
                if self.plain {
                    "\n".to_string()
                } else {
                    "  \n".to_string()
                }
            }
            "strong" | "b" => wrap("**"),
            "em" | "i" => wrap("*"),
            "del" | "s" | "strike" => wrap("~~"),
            "code" | "kbd" | "samp" => {
                let t: String = el.text().collect();
                if self.plain {
                    t
                } else {
                    code_span(&t)
                }
            }
            "a" => {
                let text = inner();
                match el.value().attr("href") {
                    Some(href) if !self.plain && !href.starts_with("javascript:") => {
                        format!("[{}]({})", text.trim(), href.replace(' ', "%20"))
                    }
                    _ => text,
                }
            }
            "img" => {
                let alt = el.value().attr("alt").unwrap_or("");
                match el.value().attr("src") {
                    Some(src) if !self.plain => format!("![{}]({})", escape_md(alt), src),
                    _ => alt.to_string(),
                }
            }
            _ if BLOCKS.contains(&name) => {
                let mut s = String::new();
                self.block(el, &mut s, 0);
                s.trim().replace('\n', " ")
            }
            _ => inner(),
        }
    }

    fn lead(&self, line: &str) -> String {
        if self.plain {
            line.to_string()
        } else {
            escape_line_start(line)
        }
    }

    fn flush(&self, buf: &mut String, out: &mut String) {
        let t = buf.trim();
        if !t.is_empty() {
            for line in t.lines() {
                out.push_str(&self.lead(line.trim_start()));
                out.push('\n');
            }
            out.push('\n');
        }
        buf.clear();
    }

    fn children_blocks(&self, el: ElementRef<'_>, out: &mut String, depth: usize) {
        let mut buf = String::new();
        for child in el.children() {
            match child.value() {
                Node::Text(t) => {
                    let c = collapse(t);
                    if self.plain {
                        buf.push_str(&c);
                    } else {
                        buf.push_str(&escape_md(&c));
                    }
                }
                Node::Element(e) => {
                    let Some(ce) = ElementRef::wrap(child) else {
                        continue;
                    };
                    if BLOCKS.contains(&e.name()) {
                        self.flush(&mut buf, out);
                        self.block(ce, out, depth);
                    } else {
                        buf.push_str(&self.inline_element(ce));
                    }
                }
                _ => {}
            }
        }
        self.flush(&mut buf, out);
    }

    fn list(&self, el: ElementRef<'_>, out: &mut String, depth: usize, ordered: bool) {
        let mut n: u64 = el
            .value()
            .attr("start")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let indent = "  ".repeat(depth);
        for child in el.children().filter_map(ElementRef::wrap) {
            if child.value().name() != "li" {
                continue;
            }
            let marker = if ordered {
                let m = format!("{n}. ");
                n += 1;
                m
            } else {
                "- ".to_string()
            };
            let mut head = String::new();
            let mut nested = String::new();
            for c in child.children() {
                match c.value() {
                    Node::Text(t) => {
                        let s = collapse(t);
                        head.push_str(&if self.plain { s } else { escape_md(&s) });
                    }
                    Node::Element(e) => {
                        let Some(ce) = ElementRef::wrap(c) else {
                            continue;
                        };
                        match e.name() {
                            "ul" => self.list(ce, &mut nested, depth + 1, false),
                            "ol" => self.list(ce, &mut nested, depth + 1, true),
                            _ => head.push_str(&self.inline_element(ce)),
                        }
                    }
                    _ => {}
                }
            }
            out.push_str(&indent);
            out.push_str(&marker);
            out.push_str(&self.lead(head.trim()));
            out.push('\n');
            out.push_str(&nested);
        }
        if depth == 0 {
            out.push('\n');
        }
    }

    fn table(&self, el: ElementRef<'_>, out: &mut String) {
        let Ok(row_sel) = Selector::parse("tr") else {
            return;
        };
        let rows: Vec<Vec<String>> = el
            .select(&row_sel)
            .map(|tr| {
                tr.children()
                    .filter_map(ElementRef::wrap)
                    .filter(|c| matches!(c.value().name(), "td" | "th"))
                    .map(|c| self.inline(c).trim().to_string())
                    .collect()
            })
            .filter(|r: &Vec<String>| !r.is_empty())
            .collect();
        let Some(width) = rows.iter().map(Vec::len).max() else {
            return;
        };
        for (i, row) in rows.iter().enumerate() {
            let mut cells = row.clone();
            cells.resize(width, String::new());
            if self.plain {
                out.push_str(&cells.join("\t"));
            } else {
                out.push_str(&format!("| {} |", cells.join(" | ")));
            }
            out.push('\n');
            if i == 0 && !self.plain {
                out.push_str(&format!("|{}\n", " --- |".repeat(width)));
            }
        }
        out.push('\n');
    }

    fn block(&self, el: ElementRef<'_>, out: &mut String, depth: usize) {
        let name = el.value().name();
        if SKIP.contains(&name) {
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level: usize = name[1..].parse().unwrap_or(1);
                let text = self.inline(el);
                let text = text.trim();
                if !text.is_empty() {
                    if !self.plain {
                        out.push_str(&"#".repeat(level));
                        out.push(' ');
                    }
                    out.push_str(text);
                    out.push_str("\n\n");
                }
            }
            "p" | "dt" | "dd" | "figcaption" | "address" => {
                let mut buf = self.inline(el);
                self.flush(&mut buf, out);
            }
            "ul" => self.list(el, out, depth, false),
            "ol" => self.list(el, out, depth, true),
            "li" => {
                let text = self.lead(self.inline(el).trim());
                out.push_str(&format!("- {text}\n\n"));
            }
            "hr" => out.push_str(if self.plain { "\n" } else { "---\n\n" }),
            "pre" => {
                let code: String = el.text().collect();
                if self.plain {
                    out.push_str(code.trim_end());
                    out.push_str("\n\n");
                } else {
                    let lang = el
                        .children()
                        .filter_map(ElementRef::wrap)
                        .find(|c| c.value().name() == "code")
                        .and_then(|c| c.value().attr("class"))
                        .and_then(|cls| {
                            cls.split_whitespace()
                                .find_map(|c| c.strip_prefix("language-"))
                        })
                        .unwrap_or("");
                    let fence = "`".repeat(longest_run(&code, '`').max(2) + 1);
                    out.push_str(&format!("{fence}{lang}\n{}\n{fence}\n\n", code.trim_end()));
                }
            }
            "blockquote" => {
                let mut inner = String::new();
                self.children_blocks(el, &mut inner, depth);
                let prefix = if self.plain { "  " } else { "> " };
                for line in inner.trim().lines() {
                    out.push_str(prefix.trim_end());
                    if !line.is_empty() {
                        out.push_str(&prefix[prefix.trim_end().len()..]);
                        out.push_str(line);
                    }
                    out.push('\n');
                }
                out.push('\n');
            }
            "table" => self.table(el, out),
            _ => self.children_blocks(el, out, depth),
        }
    }
}

fn render_html(source: &str, plain: bool) -> String {
    let doc = Html::parse_document(source);
    let r = Renderer { plain };
    let mut out = String::new();
    let body = Selector::parse("body")
        .ok()
        .and_then(|s| doc.select(&s).next());
    match body {
        Some(b) => r.block(b, &mut out, 0),
        None => r.block(doc.root_element(), &mut out, 0),
    }
    tidy(&out)
}

pub fn html_to_md(html: &str) -> String {
    render_html(html, false)
}

pub fn html_to_txt(html: &str) -> String {
    render_html(html, true)
}
