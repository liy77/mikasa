use mikasa_precise::to_rust;
use quote::ToTokens;

#[test]
fn precise_uikit_imports_use_the_actual_host_types() {
    let source = r#"
#[cfg(windows)]
import {desktop_glass, SignalBridge} from @uikit
#[cfg(not(windows))]
import {SignalBridge} from @uikit
func void update(bridge: &mut SignalBridge<'_>) {
    bridge.set_i32("count", bridge.get_i32("count") + 1)
}
"#;
    let generated = to_rust(source).expect("precise import translation");
    let parsed = syn::parse_file(&generated).expect("generated Rust syntax");
    let uses: Vec<_> = parsed
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Use(u) => Some(u),
            _ => None,
        })
        .collect();
    assert_eq!(uses.len(), 2);
    assert!(uses.iter().all(|u| u.leading_colon.is_some()));
    assert_eq!(
        uses[0].tree.to_token_stream().to_string(),
        "mui_runtime :: native :: { desktop_glass , SignalBridge }"
    );
    assert_eq!(
        uses[1].tree.to_token_stream().to_string(),
        "mui_runtime :: native :: { SignalBridge }"
    );
    assert_eq!(uses[0].attrs.len(), 1);
    assert_eq!(uses[1].attrs.len(), 1);
    assert!(generated.contains("bridge.set_i32"));
}

#[test]
fn precise_uikit_does_not_alias_the_hosted_builder() {
    assert!(to_rust("import {Window} from @uikit\n").is_err());
}

#[test]
fn precise_ai_imports_use_the_engine_of_the_library() {
    let generated = to_rust("import {AiClient, AiEvent} from @ai\n").expect("translation");
    assert!(
        generated.contains("use ::mikasa_ai:: {AiClient, AiEvent}"),
        "{generated}"
    );
    assert!(to_rust("import {AiSecret} from @ai\n").is_err());
}

#[test]
fn precise_quic_peer_imports_are_explicit() {
    let generated = to_rust("import {QuicPeer, PeerEvent} from @quic\n").unwrap();
    assert!(generated.contains("use ::mikasa_quic:: {QuicPeer, PeerEvent}"));
    assert!(to_rust("import {Unverified} from @quic\n").is_err());
}
