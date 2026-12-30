// how fast a long list may be looked up before youtube starts refusing, and what to do when it does

use super::{match_track_detailed, MatchOutcome, SpotifyTrack};
use crate::youtube::innertube::InnerTube;
use std::future::Future;
use std::time::Duration;

const PACING_BASE_MS: u64 = 420;
const PACING_JITTER_MS: u64 = 220;
const BACKOFF_SECS: [u64; 3] = [3, 8, 20];
const ASK_AGAIN_AFTER: Duration = Duration::from_millis(1500);
// this many failures in a row and the rest would fail too
pub const ERROR_LIMIT: usize = 5;

pub fn pacing_delay(step: usize) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mix = nanos.wrapping_add((step as u64).wrapping_mul(73));
    Duration::from_millis(PACING_BASE_MS + (mix % PACING_JITTER_MS))
}

#[derive(Debug)]
pub enum MatchFailure {
    // still refused after every wait, going on would only make it last longer
    Blocked,
    Failed(String),
}

// on_refused hears the error and how long the wait is, none when it gives up
pub async fn match_patiently(
    innertube: &InnerTube,
    track: &SpotifyTrack,
    on_refused: impl FnMut(&str, Option<u64>) + Send,
) -> Result<Option<MatchOutcome>, MatchFailure> {
    ask_patiently(|| match_track_detailed(innertube, track), on_refused).await
}

// waits longer each time while youtube refuses. a failure or an empty hand is asked about once more:
// about one search in a hundred leaves out a song that the same search finds a second later
async fn ask_patiently<T, F: Future<Output = Result<Option<T>, String>>>(
    ask: impl Fn() -> F,
    mut on_refused: impl FnMut(&str, Option<u64>),
) -> Result<Option<T>, MatchFailure> {
    let mut waits = BACKOFF_SECS.iter();
    let mut asked_again = false;
    loop {
        match ask().await {
            Ok(Some(found)) => return Ok(Some(found)),
            Err(err) if InnerTube::is_rate_limit_or_block_error(&err) => {
                let wait = waits.next().copied();
                on_refused(&err, wait);
                let Some(secs) = wait else { return Err(MatchFailure::Blocked) };
                tokio::time::sleep(Duration::from_secs(secs)).await;
            }
            Ok(None) if asked_again => return Ok(None),
            Err(err) if asked_again => return Err(MatchFailure::Failed(err)),
            Ok(None) | Err(_) => {
                asked_again = true;
                tokio::time::sleep(ASK_AGAIN_AFTER).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacing_stays_within_its_jitter() {
        for step in 0..64 {
            let ms = pacing_delay(step).as_millis() as u64;
            assert!((PACING_BASE_MS..PACING_BASE_MS + PACING_JITTER_MS).contains(&ms), "step {step} waited {ms}");
        }
    }

    #[tokio::test]
    async fn a_song_counts_as_missing_only_after_a_second_look() {
        async fn ask(answers: [Result<Option<u8>, String>; 2]) -> (Result<Option<u8>, MatchFailure>, usize) {
            let asked = std::cell::Cell::new(0);
            let got = ask_patiently(
                || {
                    let answer = answers[asked.replace(asked.get() + 1)].clone();
                    async move { answer }
                },
                |_, _| {},
            )
            .await;
            (got, asked.get())
        }
        let broken = || Err::<Option<u8>, _>("connection reset".to_string());
        let (left_out, dropped, absent, down) =
            tokio::join!(ask([Ok(None), Ok(Some(1))]), ask([broken(), Ok(Some(2))]), ask([Ok(None), Ok(None)]), ask([broken(), broken()]));
        assert!(matches!(left_out, (Ok(Some(1)), 2)));
        assert!(matches!(dropped, (Ok(Some(2)), 2)));
        assert!(matches!(absent, (Ok(None), 2)));
        assert!(matches!(down, (Err(MatchFailure::Failed(_)), 2)));
    }
}
