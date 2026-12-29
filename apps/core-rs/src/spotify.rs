use lumard_language::tr;
use reqwest::Client;
use serde::Deserialize;
use thiserror::Error;

use crate::config::Config;

#[derive(Debug, Error)]
pub enum SpotifyError {
    #[error("SPOTIFY_NOT_CONFIGURED")]
    NotConfigured,
    #[error(
        "{}",
        tr("Spotify não encontrou essa faixa", "Spotify did not find that track")
    )]
    TrackNotFound,
    #[error(
        "{}",
        tr(
            "Não achei essa playlist entre as suas no Spotify",
            "I did not find that playlist among yours on Spotify"
        )
    )]
    PlaylistNotFound,
    #[error(
        "{}",
        tr("SPOTIFY_USER_ID não configurado", "SPOTIFY_USER_ID is not configured")
    )]
    UserNotConfigured,
    #[error("{}", tr("Spotify API indisponível", "Spotify API unavailable"))]
    Request(#[from] reqwest::Error),
    #[error(
        "{}",
        tr("resposta inválida do Spotify", "invalid response from Spotify")
    )]
    InvalidResponse,
}

#[derive(Clone)]
pub struct SpotifyClient {
    client_id: String,
    client_secret: String,
    user_id: String,
    client: Client,
}

#[derive(Debug, Clone)]
pub struct SpotifyPlaylist {
    pub name: String,
    pub uri: String,
}

#[derive(Debug, Deserialize)]
struct PlaylistsResponse {
    items: Vec<Option<PlaylistItem>>,
}

#[derive(Debug, Deserialize)]
struct PlaylistItem {
    name: String,
    uri: String,
}

#[derive(Debug, Clone)]
pub struct SpotifyTrack {
    pub name: String,
    pub artists: String,
    pub uri: String,
}

#[derive(Debug, Deserialize)]
struct AccessTokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    tracks: SearchTracks,
}

#[derive(Debug, Deserialize)]
struct SearchTracks {
    items: Vec<SearchTrack>,
}

#[derive(Debug, Deserialize)]
struct SearchTrack {
    name: String,
    uri: String,
    artists: Vec<SearchArtist>,
    #[serde(default)]
    popularity: u32,
}

#[derive(Debug, Deserialize)]
struct SearchArtist {
    name: String,
}

impl SpotifyClient {
    pub fn from_config(config: &Config) -> Self {
        Self {
            client_id: config.spotify_client_id.clone(),
            client_secret: config.spotify_client_secret.clone(),
            user_id: config.spotify_user_id.clone(),
            client: Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
        }
    }

    pub fn configured(&self) -> bool {
        !self.client_id.trim().is_empty() && !self.client_secret.trim().is_empty()
    }

    async fn access_token(&self) -> Result<String, SpotifyError> {
        Ok(self
            .client
            .post("https://accounts.spotify.com/api/token")
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(&[("grant_type", "client_credentials")])
            .send()
            .await?
            .error_for_status()?
            .json::<AccessTokenResponse>()
            .await?
            .access_token)
    }

    /// Looks only through the user's own public playlists (`SPOTIFY_USER_ID`):
    /// a global playlist search answers "playlist de foco" with whatever
    /// strangers named that way, not the one he means.
    pub async fn find_playlist(&self, query: &str) -> Result<SpotifyPlaylist, SpotifyError> {
        if !self.configured() {
            return Err(SpotifyError::NotConfigured);
        }
        if self.user_id.trim().is_empty() {
            return Err(SpotifyError::UserNotConfigured);
        }
        let query = query.trim();
        if query.is_empty() || query.chars().count() > 200 {
            return Err(SpotifyError::PlaylistNotFound);
        }
        let token = self.access_token().await?;
        let result = self
            .client
            .get(format!(
                "https://api.spotify.com/v1/users/{}/playlists",
                self.user_id.trim()
            ))
            .bearer_auth(token)
            .query(&[("limit", "50")])
            .send()
            .await?
            .error_for_status()?
            .json::<PlaylistsResponse>()
            .await?;
        let playlists: Vec<PlaylistItem> = result.items.into_iter().flatten().collect();
        let best = best_playlist(query, &playlists).ok_or(SpotifyError::PlaylistNotFound)?;
        Ok(SpotifyPlaylist {
            name: best.name.trim().to_string(),
            uri: best.uri.clone(),
        })
    }

    pub async fn find_track(&self, query: &str) -> Result<SpotifyTrack, SpotifyError> {
        if !self.configured() {
            return Err(SpotifyError::NotConfigured);
        }
        let query = query.trim();
        if query.is_empty() || query.chars().count() > 200 {
            return Err(SpotifyError::TrackNotFound);
        }
        let token = self.access_token().await?;
        let result = self
            .client
            .get("https://api.spotify.com/v1/search")
            .bearer_auth(token)
            .query(&[("q", query), ("type", "track"), ("limit", "10")])
            .send()
            .await?
            .error_for_status()?
            .json::<SearchResponse>()
            .await?;
        let track = best_match(query, result.tracks.items).ok_or(SpotifyError::TrackNotFound)?;
        let artists = track
            .artists
            .into_iter()
            .map(|artist| artist.name)
            .collect::<Vec<_>>()
            .join(", ");
        if track.uri.is_empty() || track.name.is_empty() {
            return Err(SpotifyError::InvalidResponse);
        }
        Ok(SpotifyTrack {
            name: track.name,
            artists,
            uri: track.uri,
        })
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Equal, or one dropped letter apart ("black" heard for "back"). Swapped
/// letters don't count: "money" must not match "honey".
fn close_enough(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let (short, long) = if left.len() < right.len() {
        (left, right)
    } else {
        (right, left)
    };
    if short.chars().count() < 3 || long.chars().count() != short.chars().count() + 1 {
        return false;
    }
    let long: Vec<char> = long.chars().collect();
    (0..long.len()).any(|skip| {
        long.iter()
            .enumerate()
            .filter(|(index, _)| *index != skip)
            .map(|(_, character)| *character)
            .eq(short.chars())
    })
}

/// Spoken words rarely match a playlist name exactly ("foco" for "Focus
/// Zone", "focos" for "Focused"): a shared three-letter start counts too.
fn playlist_word_matches(spoken: &str, name_word: &str) -> bool {
    close_enough(spoken, name_word)
        || (spoken.chars().count() >= 3
            && name_word.chars().count() >= 3
            && spoken.chars().take(3).eq(name_word.chars().take(3)))
}

/// Most shared words wins; on a tie the earlier playlist in the user's list.
fn best_playlist<'a>(query: &str, playlists: &'a [PlaylistItem]) -> Option<&'a PlaylistItem> {
    let query_words = words(query);
    let mut best: Option<(&PlaylistItem, usize)> = None;
    for playlist in playlists {
        let name_words = words(&playlist.name);
        let score = query_words
            .iter()
            .filter(|word| {
                name_words
                    .iter()
                    .any(|candidate| playlist_word_matches(word, candidate))
            })
            .count();
        if score > 0 && best.is_none_or(|(_, top)| score > top) {
            best = Some((playlist, score));
        }
    }
    best.map(|(playlist, _)| playlist)
}

/// Spotify's own ranking for a spoken, half-misheard query ("black in black
/// acdc") easily puts an unrelated hit first; prefer the result whose title
/// and artist share the most words with the request, popularity as tiebreak.
fn best_match(query: &str, tracks: Vec<SearchTrack>) -> Option<SearchTrack> {
    let query_words = words(query);
    tracks.into_iter().max_by_key(|track| {
        let artists = track
            .artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let track_words = words(&format!("{} {artists}", track.name));
        let overlap = query_words
            .iter()
            .filter(|word| {
                track_words
                    .iter()
                    .any(|candidate| close_enough(word, candidate))
            })
            .count() as u32;
        overlap * 1_000 + track.popularity
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(name: &str, artist: &str, popularity: u32) -> SearchTrack {
        SearchTrack {
            name: name.to_string(),
            uri: format!("spotify:track:{name}"),
            artists: vec![SearchArtist {
                name: artist.to_string(),
            }],
            popularity,
        }
    }

    #[test]
    fn prefers_the_track_matching_a_misheard_title() {
        let tracks = vec![
            track("What Do You Do for Money Honey", "AC/DC", 70),
            track("Back In Black", "AC/DC", 85),
            track("Black", "Pearl Jam", 80),
        ];
        let best = best_match("Black in Black AC/DC", tracks).expect("a match");
        assert_eq!(best.name, "Back In Black");
    }

    #[test]
    fn tolerates_one_letter_differences_only() {
        assert!(close_enough("black", "back"));
        assert!(close_enough("black", "blacks"));
        assert!(!close_enough("money", "honey"));
        assert!(!close_enough("in", "on"));
    }

    fn playlist(name: &str) -> PlaylistItem {
        PlaylistItem {
            name: name.to_string(),
            uri: format!("spotify:playlist:{name}"),
        }
    }

    #[test]
    fn matches_a_playlist_by_a_loose_spoken_name() {
        let lists = [
            playlist("Bossa & Vybes"),
            playlist("Focus Zone"),
            playlist("Focused"),
        ];
        assert_eq!(best_playlist("focos", &lists).unwrap().name, "Focus Zone");
        assert_eq!(best_playlist("focused", &lists).unwrap().name, "Focus Zone");
        assert_eq!(
            best_playlist("bossa", &lists).unwrap().name,
            "Bossa & Vybes"
        );
        assert!(best_playlist("sertanejo", &lists).is_none());
    }
}
