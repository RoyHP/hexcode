//! Claude, by its API: a question at once, with the answer as it is written, or many
//! handed in together for half the price and fetched when they are done.
//!
//! No model is given a tool, a file or an address to fetch: it is given text and gives
//! back text, in the shape that was asked for. An answer that did not end well (it was
//! declined, cut off, or not in that shape) is no answer; what it cost is counted all
//! the same.

use std::time::Duration;

// (Of the crate's two sets of types only the one that knows of fallbacks is used, also
// where the other would do: each of them makes the app a good deal larger.)
use anthropic::{
    ApiErrorKind, CallError, StreamError,
    error::ErrorCode,
    types::beta::messages::{
        BetaCacheControl, BetaContentBlock, BetaEffortLevel, BetaFallbacksParam,
        BetaJsonOutputFormat, BetaMessage, BetaMessageParam, BetaMessageStreamEvent,
        BetaOutputConfig, BetaTextBlockParam, MessageCreateParams,
        batches::{
            BatchCreateRequest, BatchCreateRequestParams, BetaMessageBatchProcessingStatus,
            BetaMessageBatchResult,
        },
    },
};
use serde::Serialize;
use tokio::time::Instant;

use super::{
    Secret,
    asking::{Question, SORTER, WRITER},
    money,
    net::is_here,
};

/// How long the first word of an answer is waited for, how long the next, and how long
/// all of it. (While a model thinks there may be half a minute between two signs of
/// life.)
const TO_BEGIN: Duration = Duration::from_secs(60);
const TO_GO_ON: Duration = Duration::from_secs(100);
const TO_END: Duration = Duration::from_secs(6 * 60);
const EVENT_MOST: usize = 4 << 20;
const ANSWER_MOST: usize = 64 << 20;
const FALLBACK: &str = "server-side-fallback-2026-07-01";

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It would not answer this; another try would end the same way.
    Declined,
    /// It was cut off, or is not in the shape that was asked for.
    TooLong,
    Shapeless,
    /// The key is not taken, or not for this; or there is no money on it.
    Key,
    NotAllowed,
    Money,
    /// Too much was asked, or there is a fault at the other end.
    Busy(Option<Duration>),
    Fault(u16),
    Offline,
    /// It was in a batch that came to nothing for it.
    Dropped,
}

impl Ended {
    /// Whether the same question may well be answered later.
    pub fn passing(self) -> bool {
        match self {
            Self::Busy(_) | Self::Offline | Self::Dropped => true,
            Self::Fault(status) => status >= 500 || status == 408 || status == 409,
            _ => false,
        }
    }

    /// Whether it is not about the question at all: no other would be answered either.
    pub fn is_general(self) -> bool {
        match self {
            Self::Declined | Self::TooLong | Self::Shapeless | Self::Dropped => false,
            Self::Fault(status) => status >= 500,
            _ => true,
        }
    }

    /// In words for the user.
    pub fn said(self) -> &'static str {
        match self {
            Self::Declined => "Claude declined to answer this one.",
            Self::TooLong => "Claude's answer was longer than it may be.",
            Self::Shapeless => "Claude's answer could not be read.",
            Self::Key => "Anthropic does not take this key: connect Claude again.",
            Self::NotAllowed => "This key may not use the models that Adjutant asks.",
            Self::Money => {
                "There is no credit left on this key, or its limit is reached: see Billing in \
                 the Claude Console."
            }
            Self::Busy(_) => "Claude is asked too much at the moment.",
            Self::Fault(_) => "There is a fault at Anthropic at the moment.",
            Self::Offline => "Claude cannot be reached.",
            Self::Dropped => "Claude did not get to this one.",
        }
    }

    fn of_api(kind: &ApiErrorKind, status: u16, wait: Option<Duration>) -> Self {
        match kind {
            ApiErrorKind::Authentication => Self::Key,
            ApiErrorKind::PermissionDenied | ApiErrorKind::NotFound => Self::NotAllowed,
            ApiErrorKind::PaymentRequired => Self::Money,
            ApiErrorKind::RateLimit => Self::Busy(wait),
            ApiErrorKind::Overloaded | ApiErrorKind::ServiceUnavailable => Self::Busy(wait),
            _ => Self::Fault(status),
        }
    }

    fn of_call(error: &CallError) -> Self {
        match error {
            CallError::Api(error) => {
                let spent = [
                    ErrorCode::EnforcedSpendLimitReached,
                    ErrorCode::ContractSpendLimitReached,
                ];
                if error.error_code().is_some_and(|code| spent.contains(code)) {
                    return Self::Money;
                }
                let status = error.status().as_u16();
                Self::of_api(&error.kind(), status, error.retry_after())
            }
            CallError::Timeout(_) | CallError::Connection(_) => Self::Offline,
            CallError::Decode(_) => Self::Shapeless,
            CallError::Request(_) => Self::Fault(400),
            _ => Self::Fault(500),
        }
    }

    fn of_stream(error: &StreamError) -> Self {
        match error {
            StreamError::Event(event) => {
                let status = if event.is_client_error() { 400 } else { 500 };
                Self::of_api(&event.kind(), status, event.retry_after())
            }
            StreamError::Timeout(_) | StreamError::Connection(_) => Self::Offline,
            StreamError::Decode(_) => Self::Shapeless,
            _ => Self::Fault(500),
        }
    }
}

/// An answer, and what it cost in millionths of a dollar, whether or not it is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub text: Result<String, Ended>,
    pub cost: u64,
}

#[derive(Clone)]
pub struct Claude {
    client: anthropic::Client,
}

impl Claude {
    pub fn new(server: &str, key: &Secret) -> Result<Self, Ended> {
        // (With `new` nothing is taken from the environment: a key that is there for
        // Claude Code is not this one, and another address is none of its business.)
        let mut builder = anthropic::ClientBuilder::new()
            .api_key(key.reveal().trim())
            .base_url(server)
            .timeout(TO_BEGIN)
            .read_timeout(TO_GO_ON)
            .max_redirects(0)
            .max_event_bytes(EVENT_MOST)
            .max_response_bytes(ANSWER_MOST);
        if is_here(server) {
            builder = builder.no_proxy();
        }
        let client = builder.build().map_err(|_| Ended::Key)?;
        Ok(Self { client })
    }

    /// Whether the key is taken, and for both models. This costs nothing.
    pub async fn hello(&self) -> Result<(), Ended> {
        for model in [SORTER, WRITER] {
            let asked = self.client.models().retrieve(model).await;
            asked.map_err(|error| Ended::of_call(&error))?;
        }
        Ok(())
    }

    /// Ask, and hear the answer as it is written: `partly` is given all that there is
    /// of it so far.
    pub async fn ask(&self, question: &Question, mut partly: impl FnMut(&str)) -> Answered {
        let message = [BetaMessageParam::user(question.about.clone())];
        let most = i64::from(question.most);
        let mut params = MessageCreateParams::new(question.model, message, most)
            .system(system(question))
            .output_config(shape(question));
        // (There is none for Haiku.)
        if question.model == WRITER {
            params = params
                .add_beta(FALLBACK)
                .fallbacks(BetaFallbacksParam::Default);
        }
        let ends = Instant::now() + TO_END;
        let call = self
            .client
            .beta()
            .messages()
            .create_stream(params)
            .accumulate();
        let mut stream = match tokio::time::timeout_at(ends, call).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => return nothing(Ended::of_call(&error)),
            Err(_) => return nothing(Ended::Offline),
        };
        let mut text = String::new();
        loop {
            let ended = match tokio::time::timeout_at(ends, stream.try_next()).await {
                Ok(Ok(Some(event))) => {
                    // (Another model may have taken over, and begins anew.)
                    if matches!(event, BetaMessageStreamEvent::ContentBlockStart(_)) {
                        text.clear();
                    }
                    if let Some(more) = event.text_delta() {
                        text.push_str(more);
                        partly(&text);
                    }
                    continue;
                }
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(Ended::of_stream(&error)),
                Err(_) => Some(Ended::Offline),
            };
            // (What was written until it broke off is billed.)
            let Some(message) = stream.message_so_far() else {
                return nothing(ended.unwrap_or(Ended::Shapeless));
            };
            let cost = cost_of(message.model.as_str(), &message.usage, false);
            let stop = message.stop_reason.as_ref().map(|stop| stop.as_str());
            let text = match ended {
                Some(ended) => Err(ended),
                None => well_ended(stop).and_then(|()| last_text(message)),
            };
            return Answered { text, cost };
        }
    }

    /// Hand questions in, each by a name of its own, to be answered within a day.
    pub async fn hand_in(&self, questions: &[(String, Question)]) -> Result<String, Ended> {
        let requests = questions.iter().map(|(name, question)| {
            let params = BatchCreateRequestParams::builder()
                .model(question.model)
                .messages([BetaMessageParam::user(question.about.clone())])
                .max_tokens(i64::from(question.most))
                .system(system(question))
                .output_config(shape(question))
                .build();
            BatchCreateRequest::builder()
                .custom_id(name.clone())
                .params(params)
                .build()
        });
        let batches = self.client.beta().messages().batches();
        // (Once: if the answer is lost it may be there all the same, and be paid twice.)
        let made = batches
            .create(requests.collect::<Vec<_>>())
            .max_retries(0)
            .await;
        made.map(|batch| batch.id)
            .map_err(|error| Ended::of_call(&error))
    }

    /// The answers to what was handed in, by their names, if they are all there.
    pub async fn fetch(&self, batch: &str) -> Result<Option<Vec<(String, Answered)>>, Ended> {
        let batches = self.client.beta().messages().batches();
        let about = batches.retrieve(batch).await;
        let about = about.map_err(|error| match Ended::of_call(&error) {
            // (It is not there any more, or is another account's.)
            Ended::NotAllowed => Ended::Dropped,
            ended => ended,
        })?;
        if about.processing_status != BetaMessageBatchProcessingStatus::Ended {
            return Ok(None);
        }
        let mut results = batches
            .results(batch)
            .await
            .map_err(|error| Ended::of_call(&error))?;
        let mut answers = Vec::new();
        loop {
            let line = tokio::time::timeout(TO_GO_ON, results.try_next()).await;
            let line = match line {
                Ok(Ok(Some(line))) => line,
                Ok(Ok(None)) => return Ok(Some(answers)),
                Ok(Err(error)) => return Err(Ended::of_stream(&error)),
                Err(_) => return Err(Ended::Offline),
            };
            let answered = match line.result {
                BetaMessageBatchResult::Succeeded(result) => {
                    let message = &result.message;
                    let stop = message.stop_reason.as_ref().map(|stop| stop.as_str());
                    Answered {
                        text: well_ended(stop).and_then(|()| last_text(message)),
                        cost: cost_of(message.model.as_str(), &message.usage, true),
                    }
                }
                BetaMessageBatchResult::Errored(_) => nothing(Ended::Fault(500)),
                _ => nothing(Ended::Dropped),
            };
            answers.push((line.custom_id, answered));
            // (Nobody handed in as many.)
            if answers.len() > 10_000 {
                return Err(Ended::Shapeless);
            }
        }
    }

    /// Have a batch deleted there, once it is read. Whether it is gone.
    pub async fn delete(&self, batch: &str) -> bool {
        let gone = self.client.beta().messages().batches().delete(batch).await;
        // (An answer that cannot be read is one to a thing that was done.)
        let done = [Ended::NotAllowed, Ended::Shapeless];
        gone.is_ok() || gone.is_err_and(|e| done.contains(&Ended::of_call(&e)))
    }

    /// Have what is not done yet of a batch not done any more.
    pub async fn cancel(&self, batch: &str) {
        let _ = self.client.beta().messages().batches().cancel(batch).await;
    }
}

/// The rules of a question, and what the user has said, up to which it is the same from
/// one to the next and comes from the cache.
fn system(question: &Question) -> [BetaTextBlockParam; 2] {
    let orders = BetaTextBlockParam::new(question.orders.clone());
    [
        BetaTextBlockParam::new(question.rules.clone()),
        orders.cache_control(BetaCacheControl::ephemeral()),
    ]
}

/// The shape of the answer, and how much thought goes into it.
fn shape(question: &Question) -> BetaOutputConfig {
    let effort = match question.model {
        SORTER => BetaEffortLevel::Low,
        _ => BetaEffortLevel::Medium,
    };
    BetaOutputConfig::new()
        .effort(effort)
        .format(BetaJsonOutputFormat::new(question.schema.clone()))
}

fn nothing(ended: Ended) -> Answered {
    Answered {
        text: Err(ended),
        cost: 0,
    }
}

fn cost_of(model: &str, usage: &impl Serialize, batch: bool) -> u64 {
    let usage = serde_json::to_value(usage).unwrap_or_default();
    money::cost(model, &usage, batch)
}

/// Whether an answer came to its own end: this is asked before anything of it is read.
fn well_ended(stop: Option<&str>) -> Result<(), Ended> {
    match stop {
        Some("end_turn") => Ok(()),
        Some("refusal") => Err(Ended::Declined),
        Some("max_tokens" | "model_context_window_exceeded") => Err(Ended::TooLong),
        _ => Err(Ended::Shapeless),
    }
}

/// (The last one: before it may stand what another model had begun.)
fn last_text(message: &BetaMessage) -> Result<String, Ended> {
    let mut texts = message.content.iter().filter_map(|block| match block {
        BetaContentBlock::Text(block) => Some(block.text.as_str()),
        _ => None,
    });
    texts.next_back().map(str::to_owned).ok_or(Ended::Shapeless)
}

#[cfg(test)]
pub mod tests;
