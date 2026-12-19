fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(debug_assertions)]
#[test]
fn debug_build_contains_deterministic_mock_provider() {
    let marker = paper_reading_assistant_lib::providers::mock::marker();
    assert_eq!(marker, "PRPA_MOCK_PROVIDER_DEV_ONLY_MARKER");
    const REVERSED_MARKER: &str = "REKRAM_YLNO_VED_REDIVORP_KCOM_APRP";
    let reversed_back: Vec<u8> = REVERSED_MARKER.bytes().rev().collect();
    assert_eq!(reversed_back, marker.as_bytes());
    let exe = std::env::current_exe().unwrap();
    let bytes = std::fs::read(exe).unwrap();
    assert!(contains(&bytes, marker.as_bytes()));
}

#[cfg(not(debug_assertions))]
#[test]
fn release_build_compiles_out_mock_provider() {
    const REVERSED_MARKER: &str = "REKRAM_YLNO_VED_REDIVORP_KCOM_APRP";
    let needle: Vec<u8> = REVERSED_MARKER.bytes().rev().collect();
    let exe = std::env::current_exe().unwrap();
    let bytes = std::fs::read(exe).unwrap();
    assert!(
        !contains(&bytes, &needle),
        "release test binary must not include the deterministic mock provider"
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn mock_provider_is_deterministic_for_chat_streaming_and_translation() {
    use paper_reading_assistant_lib::providers::mock::MockProvider;
    use paper_reading_assistant_lib::providers::types::{
        ChatMessage, ChatRequest, ChatRole, ResponseFormat, TranslationBlock, TranslationRequest,
    };
    use paper_reading_assistant_lib::providers::{ChatProvider, TranslationProvider};

    let provider = MockProvider::new();
    let request = ChatRequest {
        model: "mock-fast".into(),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: "Explain this".into(),
        }],
        temperature: None,
        max_output_tokens: None,
        response_format: ResponseFormat::Text,
        reasoning_enabled: None,
    };
    let first = provider.chat(request.clone()).await.unwrap();
    let second = provider.chat(request.clone()).await.unwrap();
    assert_eq!(first.text, second.text);
    assert_eq!(first.text, "[mock answer] Explain this");

    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let outcome = provider
        .stream_chat(
            request,
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.text, first.text);
    assert_eq!(deltas.concat(), first.text);

    let translated = provider
        .translate_blocks(TranslationRequest {
            model: "mock-fast".into(),
            target_language: "zh-CN".into(),
            source_language: Some("en".into()),
            context_prefix: None,
            blocks: vec![
                TranslationBlock {
                    block_id: "p0_b0".into(),
                    text: "Hello".into(),
                },
                TranslationBlock {
                    block_id: "p1_b0".into(),
                    text: "World".into(),
                },
            ],
        })
        .await
        .unwrap();
    assert_eq!(translated.translations["p0_b0"], "[mock zh-CN] Hello");
    assert_eq!(translated.translations["p1_b0"], "[mock zh-CN] World");
}
