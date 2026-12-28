use lumos_arcanum::fallback::start_fallback;
use lumos_arcanum::install::install;
use lumos_arcanum::mcp::{serve_stdio, Helper};
use lumos_arcanum::session::Session;
use rand::RngCore;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    if matches!(args.next().as_deref(), Some("install")) {
        if let Err(err) = install() {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    let session = Session::new();
    let card_token = random_hex();
    let fallback = match start_fallback(session.clone(), card_token.clone()).await {
        Ok(fallback) => fallback,
        Err(err) => {
            eprintln!("Could not start the local Lumos Arcanum page: {err}");
            std::process::exit(1);
        }
    };
    let helper = Helper {
        session,
        card_token,
        fallback_url: fallback.url,
    };
    if let Err(err) = serve_stdio(helper).await {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}
