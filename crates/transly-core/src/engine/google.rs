use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;

use super::{TranslateEngine, TranslationRequest, TranslationResponse};
use crate::{Error, Result};

pub struct GoogleWebEngine {
    client: Client,
}

impl GoogleWebEngine {
    pub fn new() -> Self {
        Self::new_with_proxy(None, false)
    }

    pub fn new_with_proxy(proxy_url: Option<&str>, no_proxy: bool) -> Self {
        Self {
            client: super::build_timed_client_with_proxy(
                Client::builder()
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36"),
                std::time::Duration::from_secs(10),
                proxy_url,
                no_proxy,
            ),
        }
    }

    pub fn with_client(client: Client) -> Self {
        Self { client }
    }

    pub fn parse_gtx_response(json: &Value, engine_id: &str) -> Result<TranslationResponse> {
        // Google GTX 响应结构示例: [[["译文1", "原文1", ...], ["译文2", "原文2", ...]], ...]
        let mut translated_full = String::new();
        if let Some(sentences) = json.get(0).and_then(|v| v.as_array()) {
            for s in sentences {
                if let Some(part) = s.get(0).and_then(|v| v.as_str()) {
                    translated_full.push_str(part);
                }
            }
        }

        if translated_full.trim().is_empty() {
            return Err(Error::Engine {
                engine: engine_id.to_string(),
                message: "解析响应文本为空".to_string(),
            });
        }

        let detected = json.get(2).and_then(|v| v.as_str()).map(|s| s.to_string());

        Ok(TranslationResponse {
            text: translated_full,
            detected_source_lang: detected,
            engine: engine_id.to_string(),
        })
    }

    async fn translate_single_chunk(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResponse> {
        let sl = if source_lang.is_empty() {
            "auto"
        } else {
            source_lang
        };
        let tl = target_lang;
        let encoded_text = urlencoding::encode(text);

        // 优先使用 Chrome 扩展客户端标识（dict-chrome-ex），避免 gtx 标识在公共代理/VPN 节点被 Google 429 拦截
        let clients = ["dict-chrome-ex", "gtx"];
        let mut last_err = None;

        for client_name in clients {
            let url = format!(
                "https://translate.googleapis.com/translate_a/single?client={client_name}&sl={sl}&tl={tl}&dt=t&q={encoded_text}"
            );

            let resp = super::send_with_retry(1, std::time::Duration::from_millis(200), || {
                self.client.get(&url).send()
            })
            .await;

            match resp {
                Ok(res) => {
                    if res.status().is_success() {
                        let json: Value = res.json().await?;
                        return Self::parse_gtx_response(&json, self.id());
                    } else {
                        last_err = Some(Error::Engine {
                            engine: self.id().to_string(),
                            message: format!("HTTP 请求失败状态码: {}", res.status()),
                        });
                    }
                }
                Err(err) => {
                    last_err = Some(Error::Network(err));
                }
            }
        }

        Err(last_err.unwrap_or_else(|| Error::Engine {
            engine: self.id().to_string(),
            message: "Google 网页翻译端点请求失败".to_string(),
        }))
    }
}

/// GET 请求 `q` 参数 URL 编码后的长度上限（受 Google 端点 URL 长度限制）。
const MAX_ENCODED_QUERY_CHARS: usize = 4_000;

const MAX_CHUNK_CHARS: usize = 800;

fn encoded_len(s: &str) -> usize {
    s.chars().map(|c| if c.is_ascii() { 1 } else { 9 }).sum()
}

fn needs_chunking(text: &str) -> bool {
    encoded_len(text) > MAX_ENCODED_QUERY_CHARS
}

fn chunk_paragraph(paragraph: &str) -> Vec<String> {
    fn flush(chunks: &mut Vec<String>, current: &mut String) {
        let trimmed = current.trim();
        if !trimmed.is_empty() {
            chunks.push(trimmed.to_string());
        }
        current.clear();
    }

    fn hard_split(word: &str, chunks: &mut Vec<String>) {
        let mut buf = String::new();
        let mut buf_chars = 0usize;
        let mut buf_encoded = 0usize;
        for ch in word.chars() {
            let ch_encoded = if ch.is_ascii() { 1 } else { 9 };
            if buf_chars >= MAX_CHUNK_CHARS || buf_encoded + ch_encoded > MAX_ENCODED_QUERY_CHARS {
                chunks.push(std::mem::take(&mut buf));
                buf_chars = 0;
                buf_encoded = 0;
            }
            buf.push(ch);
            buf_chars += 1;
            buf_encoded += ch_encoded;
        }
        if !buf.is_empty() {
            chunks.push(buf);
        }
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut current_encoded = 0usize;

    for word in paragraph.split_whitespace() {
        let word_chars = word.chars().count();
        let word_encoded = encoded_len(word);

        if word_chars > MAX_CHUNK_CHARS || word_encoded > MAX_ENCODED_QUERY_CHARS {
            flush(&mut chunks, &mut current);
            current_chars = 0;
            current_encoded = 0;
            hard_split(word, &mut chunks);
            continue;
        }

        let separator = usize::from(current_chars > 0);
        if current_chars > 0
            && (current_chars + separator + word_chars > MAX_CHUNK_CHARS
                || current_encoded + separator + word_encoded > MAX_ENCODED_QUERY_CHARS)
        {
            flush(&mut chunks, &mut current);
            current_chars = 0;
            current_encoded = 0;
        }
        if current_chars > 0 {
            current.push(' ');
            current_chars += 1;
            current_encoded += 1;
        }
        current.push_str(word);
        current_chars += word_chars;
        current_encoded += word_encoded;
    }
    flush(&mut chunks, &mut current);
    chunks
}

fn needs_chunk_space(
    prev_translated: &str,
    next_translated: &str,
    prev_source_ascii_tail: bool,
) -> bool {
    let Some(next_first) = next_translated.chars().next() else {
        return false;
    };
    if next_first.is_whitespace() {
        return false;
    }
    let Some(prev_last) = prev_translated.chars().next_back() else {
        return false;
    };
    if prev_last.is_whitespace() {
        return false;
    }

    if prev_source_ascii_tail && next_first.is_ascii() {
        return true;
    }

    let prev_is_word_or_punct =
        prev_last.is_ascii_alphanumeric() || matches!(prev_last, '.' | ',' | '!' | '?' | ';' | ':');
    prev_is_word_or_punct && next_first.is_ascii_alphanumeric()
}

fn append_translated_chunk(buf: &mut String, next_chunk: &str, prev_source_ascii_tail: bool) {
    if next_chunk.is_empty() {
        return;
    }
    if !buf.is_empty() && needs_chunk_space(buf, next_chunk, prev_source_ascii_tail) {
        buf.push(' ');
    }
    buf.push_str(next_chunk);
}

impl Default for GoogleWebEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TranslateEngine for GoogleWebEngine {
    fn id(&self) -> &str {
        "google_web"
    }

    fn name(&self) -> &str {
        "Google 网页翻译"
    }

    fn capabilities(&self) -> super::EngineCapabilities {
        super::EngineCapabilities {
            id: self.id().to_string(),
            name: self.name().to_string(),
            max_batch_size: 1,
            supports_batch: false,
            requires_api_key: false,
            supports_streaming: false,
        }
    }

    async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse> {
        if needs_chunking(&req.text) {
            struct ChunkMeta {
                ascii_tail: bool,
            }

            enum ParagraphElement {
                EmptyLine,
                Chunks(Vec<ChunkMeta>),
            }

            let mut elements = Vec::new();
            let mut flat_chunk_texts = Vec::new();

            for paragraph in req.text.split('\n') {
                if paragraph.trim().is_empty() {
                    elements.push(ParagraphElement::EmptyLine);
                    continue;
                }

                let chunk_strs = chunk_paragraph(paragraph);
                let mut metas = Vec::with_capacity(chunk_strs.len());
                for chunk_str in chunk_strs {
                    let ascii_tail = chunk_str
                        .chars()
                        .next_back()
                        .map(|c| c.is_ascii())
                        .unwrap_or(false);
                    flat_chunk_texts.push(chunk_str);
                    metas.push(ChunkMeta { ascii_tail });
                }
                elements.push(ParagraphElement::Chunks(metas));
            }

            use futures::stream::{self, StreamExt};
            let futures: Vec<_> = flat_chunk_texts
                .iter()
                .map(|chunk_str| {
                    self.translate_single_chunk(chunk_str, &req.source_lang, &req.target_lang)
                })
                .collect();

            let chunk_responses: Result<Vec<TranslationResponse>> = stream::iter(futures)
                .buffered(4)
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .collect();
            let mut resp_iter = chunk_responses?.into_iter();

            let mut full_translated = String::new();
            let mut detected_lang = None;

            for element in elements {
                match element {
                    ParagraphElement::EmptyLine => {
                        full_translated.push('\n');
                    }
                    ParagraphElement::Chunks(metas) => {
                        let mut prev_source_ascii_tail = false;
                        for meta in metas {
                            if let Some(res) = resp_iter.next() {
                                if detected_lang.is_none() {
                                    detected_lang = res.detected_source_lang;
                                }
                                append_translated_chunk(
                                    &mut full_translated,
                                    &res.text,
                                    prev_source_ascii_tail,
                                );
                            }
                            prev_source_ascii_tail = meta.ascii_tail;
                        }
                        full_translated.push('\n');
                    }
                }
            }

            return Ok(TranslationResponse {
                text: full_translated.trim().to_string(),
                detected_source_lang: detected_lang,
                engine: self.id().to_string(),
            });
        }

        self.translate_single_chunk(&req.text, &req.source_lang, &req.target_lang)
            .await
    }

    async fn translate_batch_tolerant(
        &self,
        requests: &[TranslationRequest],
    ) -> Vec<Result<TranslationResponse>> {
        if requests.is_empty() {
            return Vec::new();
        }

        if requests.len() == 1 {
            return vec![self.translate(&requests[0]).await];
        }

        let chunk_size = 4;
        let mut all_results = Vec::with_capacity(requests.len());

        for chunk in requests.chunks(chunk_size) {
            let futures: Vec<_> = chunk.iter().map(|req| self.translate(req)).collect();
            let chunk_results = futures::future::join_all(futures).await;
            for res in chunk_results {
                all_results.push(res);
            }
        }

        all_results
    }

    async fn translate_batch(
        &self,
        requests: &[TranslationRequest],
    ) -> Result<Vec<TranslationResponse>> {
        let tolerant = self.translate_batch_tolerant(requests).await;
        tolerant.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_info() {
        let engine = GoogleWebEngine::new();
        assert_eq!(engine.id(), "google_web");
        assert_eq!(engine.name(), "Google 网页翻译");
        let caps = engine.capabilities();
        assert_eq!(caps.max_batch_size, 1);
        assert!(!caps.supports_batch);
        assert!(!caps.requires_api_key);
    }

    #[tokio::test]
    async fn test_translate_batch_empty() {
        let engine = GoogleWebEngine::new();
        let res = engine.translate_batch(&[]).await.unwrap();
        assert!(res.is_empty());
    }

    #[test]
    fn test_parse_gtx_response_success() {
        let sample: Value = serde_json::json!([
            [
                ["你好", "hello", null, null, 1],
                ["，世界", " world", null, null, 1]
            ],
            null,
            "en"
        ]);

        let res = GoogleWebEngine::parse_gtx_response(&sample, "google_web").unwrap();
        assert_eq!(res.text, "你好，世界");
        assert_eq!(res.detected_source_lang, Some("en".to_string()));
        assert_eq!(res.engine, "google_web");
    }

    #[test]
    fn test_chunk_paragraph_splits_cjk_without_whitespace() {
        let text = "中".repeat(2_000);
        let chunks = chunk_paragraph(&text);
        assert!(
            chunks.len() >= 5,
            "中文长段落必须切成多块，实际块数 {}",
            chunks.len()
        );
        for chunk in &chunks {
            assert!(chunk.chars().count() <= MAX_CHUNK_CHARS);
            assert!(encoded_len(chunk) <= MAX_ENCODED_QUERY_CHARS);
        }
        assert_eq!(chunks.concat(), text, "硬切不得丢失任何字符");
    }

    #[test]
    fn test_needs_chunking_uses_encoded_length_not_char_count() {
        let cjk_500 = "中".repeat(500);
        assert!(
            cjk_500.chars().count() < 1000,
            "该用例必须落在旧门槛的盲区内，否则测不到回归"
        );
        assert!(
            encoded_len(&cjk_500) > MAX_ENCODED_QUERY_CHARS,
            "中文 500 字编码后应超限"
        );
        assert!(needs_chunking(&cjk_500), "超限中文段落必须进切块分支");

        let ascii_at_limit = "a".repeat(MAX_ENCODED_QUERY_CHARS);
        assert!(!needs_chunking(&ascii_at_limit));
        assert!(needs_chunking(&format!("{ascii_at_limit}中")));

        assert!(!needs_chunking("hello 世界"));
        assert!(needs_chunking(&"a".repeat(MAX_ENCODED_QUERY_CHARS + 1)));
    }

    #[test]
    fn test_every_chunk_respects_encoded_limit_for_former_blind_spot() {
        let text = "中".repeat(500);
        let chunks = chunk_paragraph(&text);
        assert!(chunks.len() > 1, "500 字中文必须切成多块");
        for chunk in &chunks {
            assert!(
                encoded_len(chunk) <= MAX_ENCODED_QUERY_CHARS,
                "切块后仍超出编码长度上限"
            );
        }
        assert_eq!(chunks.concat(), text, "硬切不得丢失任何字符");
    }

    #[test]
    fn test_chunk_paragraph_prefers_whitespace_boundaries() {
        let text = std::iter::repeat_n("word", 500)
            .collect::<Vec<_>>()
            .join(" ");
        let chunks = chunk_paragraph(&text);
        assert!(chunks.len() > 1, "超长西文段落必须分块");
        for chunk in &chunks {
            assert!(chunk.chars().count() <= MAX_CHUNK_CHARS);
            assert!(!chunk.starts_with(' ') && !chunk.ends_with(' '));
        }
        assert_eq!(chunks.join(" "), text, "按空白切分不得丢词或改词");
    }

    #[test]
    fn test_chunk_paragraph_hard_splits_long_single_token() {
        let token = "x".repeat(2_500);
        let chunks = chunk_paragraph(&token);
        assert!(chunks.len() >= 4);
        assert!(chunks.iter().all(|c| c.chars().count() <= MAX_CHUNK_CHARS));
        assert_eq!(chunks.concat(), token);
    }

    #[test]
    fn test_chunk_paragraph_short_text_single_chunk() {
        let chunks = chunk_paragraph("hello 世界");
        assert_eq!(chunks, vec!["hello 世界".to_string()]);
    }

    #[test]
    fn test_parse_gtx_response_rejects_whitespace_only_translation() {
        let whitespace: Value = serde_json::json!([[["   ", "source", null, null, 1]], null, "en"]);

        let err = GoogleWebEngine::parse_gtx_response(&whitespace, "google_web").unwrap_err();
        assert!(err.to_string().contains("解析响应文本为空"));
    }

    #[test]
    fn test_parse_gtx_response_empty_or_malformed() {
        let empty_sentences: Value = serde_json::json!([[], null, "en"]);
        let err = GoogleWebEngine::parse_gtx_response(&empty_sentences, "google_web").unwrap_err();
        assert!(err.to_string().contains("解析响应文本为空"));

        let null_root: Value = serde_json::json!(null);
        let err2 = GoogleWebEngine::parse_gtx_response(&null_root, "google_web").unwrap_err();
        assert!(err2.to_string().contains("解析响应文本为空"));
    }

    #[test]
    fn test_needs_chunk_space_for_cjk_source_translated_to_english() {
        assert!(
            needs_chunk_space("Hello world", "This is the next part.", false),
            "中文原文译成英文时，两个英文分片之间必须补空格"
        );

        let mut buf = String::new();
        append_translated_chunk(&mut buf, "Hello world", false);
        append_translated_chunk(&mut buf, "This is the next part.", false);
        assert_eq!(buf, "Hello world This is the next part.");
        assert!(!buf.contains("worldThis"), "英文分片绝不允许粘连：{buf}");

        assert!(needs_chunk_space("Hello", "world", true));
    }

    #[test]
    fn test_append_translated_chunk_does_not_pad_chinese_output() {
        let mut buf = String::new();
        append_translated_chunk(&mut buf, "你好", true);
        append_translated_chunk(&mut buf, "世界", true);
        assert_eq!(buf, "你好世界", "中文译文之间不得插入空格：{buf}");

        assert!(!needs_chunk_space("你好", "世界", true));
        assert!(!needs_chunk_space("你好", "世界", false));

        assert!(!needs_chunk_space("你好，", "世界。", true));
    }

    #[test]
    fn test_needs_chunk_space_respects_existing_whitespace_and_empty() {
        assert!(!needs_chunk_space("Hello ", "world", true));
        assert!(!needs_chunk_space("Hello", " world", true));
        assert!(!needs_chunk_space("Hello", "\nworld", true));
        assert!(!needs_chunk_space("Hello", "", true));
        assert!(!needs_chunk_space("", "world", true));
        assert!(!needs_chunk_space("\n", "world", false));

        let mut buf = String::from("Hello");
        append_translated_chunk(&mut buf, "", true);
        assert_eq!(buf, "Hello");

        let mut para = String::from("上一段\n");
        append_translated_chunk(&mut para, "First chunk", false);
        assert_eq!(para, "上一段\nFirst chunk");
    }

    #[test]
    fn test_append_translated_chunk_leaves_no_trailing_space_at_paragraph_end() {
        let mut full = String::new();
        append_translated_chunk(&mut full, "Only chunk", true);
        full.push('\n');

        assert_eq!(full, "Only chunk\n");
        assert!(!full.contains(" \n"), "行尾不得残留多余空格：{full:?}");
        assert_eq!(full.trim(), "Only chunk");
    }
}
