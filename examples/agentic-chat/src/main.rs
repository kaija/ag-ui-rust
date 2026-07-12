//! Minimal AG-UI server: streams a word-by-word reply to the latest user message.
//! Mirrors `references/ag-ui/integrations/server-starter`.

use std::time::Duration;

use ag_ui_server::axum::agent_router;
use ag_ui_server::protocol::{Message, RunAgentInput, UserContent};
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};

struct EchoAgent;

impl Agent for EchoAgent {
    async fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        let user_text = input
            .messages
            .iter()
            .rev()
            .find_map(|m| match m {
                Message::User(u) => match &u.content {
                    UserContent::Text(t) => Some(t.clone()),
                    UserContent::Parts(_) => Some("(multimodal message)".to_string()),
                },
                _ => None,
            })
            .unwrap_or_else(|| "nothing".to_string());

        let msg = emitter.start_text_message().await?;
        for word in format!("You said: {user_text}").split_inclusive(' ') {
            msg.content(word).await?;
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        msg.end().await?;
        Ok(RunOutcome::success())
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8000);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .unwrap();
    println!("AG-UI agent listening on http://0.0.0.0:{port}");
    axum::serve(listener, agent_router(EchoAgent))
        .await
        .unwrap();
}
