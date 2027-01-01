const CARD_HTML: &str = include_str!("../ui/card.html");
const MCP_APP_JS: &str = include_str!("../ui/mcp-app.js");

pub fn load_card_html(card_token: &str) -> String {
    render_card(card_token, &rewrite_sdk(MCP_APP_JS))
}

pub fn standalone_card_html(card_token: &str) -> String {
    render_card(card_token, "")
}

fn render_card(card_token: &str, sdk: &str) -> String {
    let token = serde_json::to_string(card_token).unwrap_or_else(|_| "\"\"".into());
    CARD_HTML
        .replace("/*SDK*/", sdk)
        .replace("/*CARD_TOKEN*/", &token)
}

fn rewrite_sdk(sdk: &str) -> String {
    if let Some(idx) = sdk.rfind("export{") {
        let mut out = String::with_capacity(sdk.len() + 32);
        out.push_str(&sdk[..idx]);
        out.push_str("window.LumosMcp={App:eI,applyHostStyleVariables:yN,applyDocumentTheme:eN,applyHostFonts:fN};");
        out
    } else {
        sdk.to_string()
    }
}
