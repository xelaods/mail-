//! 確認コード・認証コード・認証リンクの検出。
//!
//! 誤検出（注文番号や電話番号をコードと思い込む）を避けるため、
//! 「コード」を示す言葉のすぐ近くにある数字・英数字だけを拾う。

const CODE_LABELS: &[&str] = &[
    "認証コード", "確認コード", "ログインコード", "サインインコード", "ワンタイムパスワード",
    "ワンタイムコード", "セキュリティコード", "verification code", "authentication code",
    "one-time password", "one-time code", "security code", "login code", "sign-in code",
    "enter this code to sign in",
];

const LINK_CONTEXT: &[&str] = &[
    "メールアドレスを確認", "メールアドレスの確認", "メールアドレスを認証", "認証リンク",
    "ログインリンク", "サインインリンク", "パスワードを再設定", "パスワードの再設定",
    "verify your email", "verify your account", "confirm your email", "reset your password",
    "password reset", "magic link", "sign-in link", "sign in link", "login link",
];

/// リンクから外すもの（配信停止・ヘルプなど）
const LINK_EXCLUDE: &[&str] = &[
    "unsubscribe", "配信停止", "配信解除", "privacy", "terms", "help", "support", "faq", "preferences", "settings",
    "mailto:", "tel:", "facebook.com", "twitter.com", "x.com/", "instagram.com", "youtube.com", "linkedin.com",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub code: String,
    pub link: String,
}


/// 全角数字・全角英字を半角に
fn to_halfwidth(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            'Ａ'..='Ｚ' => char::from_u32(c as u32 - 'Ａ' as u32 + 'A' as u32).unwrap_or(c),
            'ａ'..='ｚ' => char::from_u32(c as u32 - 'ａ' as u32 + 'a' as u32).unwrap_or(c),
            '　' => ' ',
            '：' => ':',
            '－' => '-',
            _ => c,
        })
        .collect()
}

/// コードらしいトークンか：4〜8桁の数字、または数字を含む 6〜10 文字の英数字（ハイフン区切りも可）
fn looks_like_code(tok: &str) -> bool {
    let compact: String = tok.chars().filter(|c| *c != '-' && *c != ' ').collect();
    let len = compact.chars().count();
    if !(4..=10).contains(&len) {
        return false;
    }
    if !compact.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let digits = compact.chars().filter(|c| c.is_ascii_digit()).count();
    if digits == len {
        // 年号（2026 など）はコードとみなさない
        if len == 4 && (compact.starts_with("19") || compact.starts_with("20")) {
            return false;
        }
        return len <= 8;
    }
    // 英数字混在：数字が入っていて、大文字中心（G-123456 や AB12CD など）
    digits >= 2 && len >= 6 && compact.chars().filter(|c| c.is_ascii_lowercase()).count() <= 1
}

/// 文字列を「コード候補」のトークンに分ける（"123 456" や "123-456" は1つにまとめる）
fn tokens(s: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_ascii_alphanumeric() {
            let mut j = i;
            let mut tok = String::new();
            while j < chars.len() {
                let ch = chars[j].1;
                if ch.is_ascii_alphanumeric() {
                    tok.push(ch);
                    j += 1;
                } else if (ch == '-' || ch == ' ')
                    && j + 1 < chars.len()
                    && chars[j + 1].1.is_ascii_digit()
                    && tok.chars().last().is_some_and(|l| l.is_ascii_digit())
                    && tok.len() <= 4
                {
                    // 「123 456」「123-456」形式
                    tok.push(ch);
                    j += 1;
                } else {
                    break;
                }
            }
            out.push((start, tok));
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

pub fn find_code(subject: &str, body: &str) -> Option<String> {
    let text = to_halfwidth(&format!("{subject}\n{body}"));
    let lower = text.to_ascii_lowercase();
    for label in CODE_LABELS {
        for (pos, _) in lower.match_indices(label) {
            let tail = &text[pos + label.len()..];
            let head = &text[..pos];
            if let Some((offset, token)) = tokens(tail.trim_start()).into_iter().next() {
                // Only accept a value connected directly to the label.
                let gap = tail.trim_start()[..offset].trim();
                if matches!(gap, "" | ":" | "は" | "は:" | "は：") && looks_like_code(&token) {
                    return Some(token.replace(' ', ""));
                }
            }
            let tail = tail.trim_start();
            if tail.to_ascii_lowercase().starts_with("is") {
                let rest = tail[2..].trim_start_matches(|c: char| c == ':' || c.is_whitespace());
                if let Some((0, token)) = tokens(rest).into_iter().next() {
                    if looks_like_code(&token) { return Some(token.replace(' ', "")); }
                }
            }
            if let Some((start, token)) = tokens(head).into_iter().filter(|(_, t)| looks_like_code(t)).last() {
                let gap = head[start + token.len()..].trim().to_ascii_lowercase();
                if matches!(gap.as_str(), "is your" | "is your google" | "があなたの") {
                    return Some(token.replace(' ', ""));
                }
            }
        }
    }
    None
}

/// 他のモジュールから使う版
pub fn anchors_public(html: &str) -> Vec<(String, String)> {
    anchors(html)
}

/// HTML の a 要素（href と表示文字）を拾う簡易パーサ
fn anchors(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<a ") {
        let start = from + p;
        let Some(gt) = lower[start..].find('>') else { break };
        let tag = &html[start..start + gt];
        let end = lower[start..].find("</a>").map(|e| start + e).unwrap_or(start + gt + 1);
        let inner_raw = &html[(start + gt + 1).min(end)..end];
        let inner = mail_parser::decoders::html::html_to_text(inner_raw);
        if let Some(h) = tag.to_ascii_lowercase().find("href=") {
            let rest = &tag[h + 5..];
            let Some(quote) = rest.chars().next() else { from = end.max(start + 3); continue };
            let href = if quote == '"' || quote == '\'' {
                rest[1..].split(quote).next().unwrap_or("")
            } else {
                rest.split(|c: char| c.is_whitespace()).next().unwrap_or("")
            };
            out.push((href.replace("&amp;", "&"), inner.trim().to_string()));
        }
        from = end.max(start + 3);
    }
    out
}

pub fn find_link(subject: &str, text: &str, html: &str) -> Option<String> {
    let context = format!("{subject}\n{text}").to_ascii_lowercase();
    let explicit = |s: &str| LINK_CONTEXT.iter().any(|word| s.contains(word));
    let valid = |href: &str, label: &str| {
        let Ok(url) = tauri::Url::parse(href) else { return false };
        let path = url.path().to_ascii_lowercase();
        let action = path.split('/').any(|part| matches!(part,
            "verify" | "verify-email" | "email-verification" | "confirm-email" |
            "magic-link" | "magic" | "login" | "signin" | "sign-in" | "reset-password" | "reset"));
        url.scheme() == "https" && action && (explicit(&context) || explicit(&label.to_ascii_lowercase()))
            && !LINK_EXCLUDE.iter().any(|word| href.to_ascii_lowercase().contains(word))
            && url.query_pairs().any(|(key, val)| matches!(key.as_ref(),
                "token" | "code" | "oobCode" | "ticket" | "verification_token" | "reset_token") && !val.trim().is_empty())
    };
    for (href, label) in anchors(html) {
        if valid(&href, &label) { return Some(href); }
    }
    text.split_whitespace().map(|w| w.trim_matches(|c: char| "<>()「」\"'".contains(c)))
        .find(|w| valid(w, "")).map(str::to_owned)
}

pub fn detect(subject: &str, text: &str, html: &str) -> Found {
    let body = if !text.trim().is_empty() {
        text.to_string()
    } else {
        mail_parser::decoders::html::html_to_text(html)
    };
    let body: String = body.chars().take(6000).collect();
    Found {
        code: find_code(subject, &body).unwrap_or_default(),
        link: find_link(subject, &body, html).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_codes() {
        assert_eq!(find_code("【〇〇】認証コードのお知らせ", "あなたの認証コードは 482913 です。10分間有効です。").as_deref(), Some("482913"));
        assert_eq!(find_code("ログイン確認", "確認コード：０４７７２１\nこのコードは誰にも教えないでください").as_deref(), Some("047721"));
        assert_eq!(find_code("ワンタイムパスワード", "ワンタイムパスワード\n\n  731 904  \n\n有効期限：5分").as_deref(), Some("731904"));
    }

    #[test]
    fn english_codes() {
        assert_eq!(find_code("Your verification code", "Your verification code is: 918273").as_deref(), Some("918273"));
        // 「G-」は入力欄に打たないので数字だけを拾う
        assert_eq!(find_code("G-554210 is your Google verification code", "").as_deref(), Some("554210"));
        assert_eq!(find_code("Sign in to Example", "Enter this code to sign in:\n\nK7P2QX9\n\nIt expires in 10 minutes.").as_deref(), Some("K7P2QX9"));
    }

    #[test]
    fn ignores_non_codes() {
        // 注文番号や金額はコードとして拾わない
        assert_eq!(find_code("ご注文ありがとうございます", "注文番号 2026-1028-0412\n合計 ¥6,260"), None);
        assert_eq!(find_code("来週の打ち合わせ", "2026年11月4日 15:00 から会議室 301 で"), None);
    }

    #[test]
    fn excludes_unrelated_messages() {
        assert_eq!(find_code("クーポンコード：482913", ""), None);
        assert_eq!(find_code("Shipping 482913", "Your order is ready"), None);
        assert_eq!(find_code("認証コードについて", "注文番号 482913"), None);
        assert_eq!(find_link("ご注文内容の確認", "注文の確認はこちら", r#"<a href="https://example.com/order?token=abcd">確認する</a>"#), None);
        assert_eq!(find_link("ログインリンク", "https://example.com/login", ""), None);
    }

    #[test]
    fn verification_links() {
        let html = r#"<p>メールアドレスを確認してください</p>
            <a href="https://example.com/help">ヘルプ</a>
            <a href="https://example.com/verify?token=abc&amp;u=1">メールアドレスを確認する</a>
            <a href="https://example.com/unsubscribe">配信停止</a>"#;
        assert_eq!(
            find_link("メールアドレスの確認", "メールアドレスを確認してください", html).as_deref(),
            Some("https://example.com/verify?token=abc&u=1")
        );
        assert_eq!(find_link("今週のお知らせ", "新しい記事", r#"<a href="https://example.com/post">記事を読む</a>"#), None);
    }
}
