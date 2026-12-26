//! Library searches on a thread of their own (ADR-0098): the session runs
//! them itself, with its own library connection, so no UI waits for the
//! index and both UIs only show the results. Only the newest request
//! counts; results come back through the jobs' way
//! ([`Intent::Poll`](crate::Intent::Poll)), first the assets, then the
//! browse counts.

#[cfg(not(test))]
use std::sync::mpsc;
use std::sync::mpsc::Sender;

#[cfg(not(test))]
use mapsloth_application::ports::AssetFacets;
use mapsloth_application::ports::AssetQuery;

use crate::Session;

/// A search: generation, query, and whether the library changed (an
/// import), so cached counts are stale.
pub(crate) type Request = (u64, AssetQuery, bool);

/// The search thread's inbox, once started.
#[derive(Default)]
pub(crate) struct Search {
    #[cfg_attr(test, allow(dead_code))]
    requests: Option<Sender<Request>>,
    /// Tests record the searches instead of running them.
    #[cfg(test)]
    pub(crate) asked: Vec<Request>,
}

impl Session {
    /// Searches the library for `query` in the background.
    pub(crate) fn request_search(&mut self, request: Request) {
        #[cfg(test)]
        {
            self.search.asked.push(request);
        }
        #[cfg(not(test))]
        {
            let unsent = match &self.search.requests {
                Some(requests) => requests.send(request).err().map(|e| e.0),
                None => Some(request),
            };
            if let Some(request) = unsent {
                let requests = self.start_search();
                let _ = requests.send(request);
                self.search.requests = Some(requests);
            }
        }
    }

    /// Starts the search thread with its own library connection.
    #[cfg(not(test))]
    fn start_search(&self) -> Sender<Request> {
        let (requests, inbox) = mpsc::channel::<Request>();
        let open_library = std::sync::Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            let library = match open_library() {
                Ok(library) => library,
                Err(e) => {
                    let e = format!("Asset search unavailable: {e}");
                    report.send(move |session| session.set_status(e));
                    return;
                }
            };
            // Counts of the unfiltered library are the slowest and the most
            // asked for; kept until the library changes.
            let mut unfiltered: Option<AssetFacets> = None;
            while let Ok(mut request) = inbox.recv() {
                // Typing sends many requests; only the newest one matters.
                let mut changed = request.2;
                while let Ok(newer) = inbox.try_recv() {
                    changed |= newer.2;
                    request = newer;
                }
                let (generation, query, _) = request;
                if changed {
                    unfiltered = None;
                }
                let results = library.search(&query).unwrap_or_default();
                report.send(move |s| s.assets_found(generation, results));
                let plain = query.text.trim().is_empty()
                    && query.category.is_none()
                    && query.pack.is_none()
                    && query.tags.is_empty();
                let counts = match (&unfiltered, plain) {
                    (Some(cached), true) => cached.clone(),
                    _ => {
                        let counts = library.facets(&query).unwrap_or_default();
                        if plain {
                            unfiltered = Some(counts.clone());
                        }
                        counts
                    }
                };
                report.send(move |s| s.facets_found(generation, counts));
            }
        });
        requests
    }
}
