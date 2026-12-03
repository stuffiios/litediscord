#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Friends,
    DirectMessage(String),
    Server { guild: String, channel: Option<String> },
}

#[derive(Default)]
pub struct History {
    entries: Vec<Route>,
    cursor: usize,
}

impl History {
    pub fn record(&mut self, route: Route) {
        let current = self.entries.get(self.cursor);
        if current == Some(&route) {
            return;
        }
        if let (Some(Route::Server { guild: previous, channel: None }), Route::Server { guild, channel: Some(_) }) =
            (current, &route)
        {
            if previous == guild {
                self.entries[self.cursor] = route;
                return;
            }
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(route);
        if self.entries.len() > 100 {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    pub fn target(&self, forward: bool, valid: impl Fn(&Route) -> bool) -> Option<(usize, Route)> {
        let adjacent = if forward { self.cursor.checked_add(1) } else { self.cursor.checked_sub(1) };
        let mut index = adjacent?;
        loop {
            let route = self.entries.get(index)?;
            if valid(route) {
                return Some((index, route.clone()));
            }
            index = if forward { index.checked_add(1)? } else { index.checked_sub(1)? };
        }
    }

    pub fn visit(&mut self, index: usize, route: Route) {
        self.cursor = index;
        self.entries[index] = route;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_skips_closed_routes_and_truncates_forward_on_new_navigation() {
        let mut history = History::default();
        let dm = |id: &str| Route::DirectMessage(id.into());
        history.record(Route::Friends);
        history.record(dm("closed"));
        history.record(dm("open"));
        let (index, route) = history.target(false, |route| *route != dm("closed")).unwrap();
        assert_eq!(route, Route::Friends);
        history.visit(index, route);
        assert_eq!(history.target(true, |route| *route != dm("closed")).unwrap().1, dm("open"));
        history.record(dm("new"));
        assert!(history.target(true, |_| true).is_none());
    }

    #[test]
    fn channel_loading_completes_the_same_server_entry() {
        let mut history = History::default();
        history.record(Route::Friends);
        history.record(Route::Server { guild: "g".into(), channel: None });
        history.record(Route::Server { guild: "g".into(), channel: Some("c".into()) });
        assert_eq!(history.target(false, |_| true).unwrap().1, Route::Friends);
    }
}
