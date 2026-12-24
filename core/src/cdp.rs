//! The Chrome DevTools Protocol, as far as this plugin needs it: find a frame, create a private
//! world in it, run an expression there.

use crate::{
    json::{self, Value},
    net::{self, WebSocket},
};

/// The world the script runs in. It shares the page's DOM and none of its variables, so nothing
/// the plugin defines can collide with, or be reached by, the page's own scripts.
const WORLD: &str = "gtaw-oldhud";

/// Which page to look in, and which frame of it to install into.
pub struct Site<'a> {
    /// The page that hosts the whole interface, under any of the addresses it has gone by.
    pub roots: &'a [&'a str],
    /// How the address of the frame the HUD runs in starts.
    pub frame: &'a str,
}

pub const GTA_WORLD: Site = Site {
    roots: &[
        "nui://game/ui/root.html",
        "https://cfx-nui-game/ui/root.html",
    ],
    frame: "https://cfx-nui-client/web/",
};

pub struct Client {
    socket: WebSocket,
    context: i32,
    frame_url: String,
    last_id: i32,
}

impl Client {
    /// Attaches to the frame, or says what is not there yet.
    pub fn connect(port: u16, site: &Site) -> Result<Self, String> {
        let body = net::get(port, "/json/list").map_err(|e| format!("no interface yet ({e})"))?;
        let targets = json::parse(&body).map_err(|e| format!("the target list: {e}"))?;

        let mut last = String::from("FiveM's interface is not listed yet");
        for path in candidates(&targets, site) {
            match Self::attach(port, &path, site) {
                Ok(client) => return Ok(client),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn attach(port: u16, path: &str, site: &Site) -> Result<Self, String> {
        let socket = WebSocket::connect(port, path).map_err(|e| format!("attaching: {e}"))?;
        let mut client = Self {
            socket,
            context: 0,
            frame_url: String::new(),
            last_id: 0,
        };

        let tree = client.call("Page.getFrameTree", "{}")?;
        let (id, url) = tree
            .get("frameTree")
            .and_then(|root| find_frame(root, site.frame))
            .ok_or("the GTA World frame is not loaded yet")?;
        client.frame_url = url.to_owned();

        // No universal access: the script only touches the DOM of the frame it is created in, so
        // the world gets nothing beyond what a script of that frame's own origin has.
        let params = format!(
            r#"{{"frameId":{},"worldName":{}}}"#,
            json::quote(id),
            json::quote(WORLD)
        );
        client.context = client
            .call("Page.createIsolatedWorld", &params)?
            .get("executionContextId")
            .and_then(Value::as_id)
            .ok_or("the debugger did not return an execution context")?;
        Ok(client)
    }

    pub fn frame_url(&self) -> &str {
        &self.frame_url
    }

    /// Runs an expression in the private world and returns the string it evaluates to. Anything
    /// else it evaluates to is an empty string.
    pub fn evaluate(&mut self, expression: &str) -> Result<String, String> {
        let params = format!(
            r#"{{"expression":{},"contextId":{},"returnByValue":true,"silent":true}}"#,
            json::quote(expression),
            self.context
        );
        let reply = self.call("Runtime.evaluate", &params)?;
        if let Some(thrown) = reply.get("exceptionDetails") {
            let why = match thrown.get("exception").map(|e| e.str("description")) {
                Some(description) if !description.is_empty() => description,
                _ => thrown.str("text"),
            };
            return Err(format!("the script failed: {why}"));
        }
        Ok(reply
            .get("result")
            .map_or("", |r| r.str("value"))
            .to_owned())
    }

    fn call(&mut self, method: &str, params: &str) -> Result<Value, String> {
        self.last_id += 1;
        let id = self.last_id;
        let failed = |e: &dyn std::fmt::Display| format!("{method}: {e}");

        self.socket.begin();
        self.socket
            .send(&format!(
                r#"{{"id":{id},"method":"{method}","params":{params}}}"#
            ))
            .map_err(|e| failed(&e))?;

        // Anything that is not the reply to this call is skipped. The exchange's deadline is
        // what keeps that from going on for ever.
        loop {
            let text = self.socket.receive().map_err(|e| failed(&e))?;
            let Ok(Value::Object(mut message)) = json::parse(&text) else {
                continue;
            };
            let mut take = |key: &str| {
                let at = message.iter().position(|(k, _)| k == key)?;
                Some(message.swap_remove(at).1)
            };
            if take("id").and_then(|v| v.as_id()) != Some(id) {
                continue;
            }
            if let Some(error) = take("error") {
                return Err(failed(&error.str("message")));
            }
            return take("result").ok_or_else(|| failed(&"the reply has no result"));
        }
    }
}

/// The debugging paths worth attaching to, best first: the frame's own target, which it has when
/// the browser gives it its own process, and then the page that hosts it.
fn candidates(targets: &Value, site: &Site) -> Vec<String> {
    let paths = |wanted: &dyn Fn(&str) -> bool| {
        targets
            .as_array()
            .iter()
            .filter(|t| wanted(t.str("url")))
            .filter_map(|t| page_path(t.str("webSocketDebuggerUrl")))
            .collect::<Vec<_>>()
    };
    let mut found = paths(&|url| url.starts_with(site.frame));
    found.extend(paths(&|url| site.roots.contains(&url)));
    found
}

/// The path to a target. The debugger hands back a whole `ws://` address; only the target's id
/// is taken from it, and only if it looks like one. The rest is not used, so it cannot matter
/// what it says.
fn page_path(url: &str) -> Option<String> {
    let (_, id) = url.rsplit_once("/devtools/page/")?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (1..=128)
        .contains(&id.len())
        .then_some(id)
        .filter(|id| id.bytes().all(plain))
        .map(|id| format!("/devtools/page/{id}"))
}

/// Depth first, the first frame whose address starts with `prefix`, as its id and address.
fn find_frame<'a>(node: &'a Value, prefix: &str) -> Option<(&'a str, &'a str)> {
    if let Some(frame) = node.get("frame") {
        let (id, url) = (frame.str("id"), frame.str("url"));
        if url.starts_with(prefix) && !id.is_empty() {
            return Some((id, url));
        }
    }
    node.get("childFrames")?
        .as_array()
        .iter()
        .find_map(|child| find_frame(child, prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_target_id_is_taken_from_an_address() {
        assert_eq!(
            page_path("ws://127.0.0.1:13172/devtools/page/0AF-b_9").as_deref(),
            Some("/devtools/page/0AF-b_9")
        );
        // Wherever it claims to be, the connection goes to loopback.
        assert_eq!(
            page_path("ws://127.0.0.1@evil.example/devtools/page/AB").as_deref(),
            Some("/devtools/page/AB")
        );
        for bad in [
            "",
            "ws://127.0.0.1:13172/",
            "ws://127.0.0.1:13172/devtools/page/",
            "ws://127.0.0.1:13172/devtools/browser/AB",
            "ws://127.0.0.1:13172/devtools/page/AB?x",
            "ws://127.0.0.1:13172/devtools/page/AB\r\nX: y",
            "ws://127.0.0.1:13172/devtools/page/../browser",
        ] {
            assert_eq!(page_path(bad), None, "accepted {bad:?}");
        }
        assert_eq!(
            page_path(&format!("/devtools/page/{}", "A".repeat(129))),
            None
        );
    }

    #[test]
    fn the_frames_own_target_comes_first() {
        let target = |url: &str, id: &str| {
            format!(r#"{{"url":"{url}","webSocketDebuggerUrl":"ws://x/devtools/page/{id}"}}"#)
        };
        let list = format!(
            "[{},{},{},{{}},7]",
            target("nui://game/ui/root.html", "ROOT"),
            target("https://elsewhere/", "OTHER"),
            target("https://cfx-nui-client/web/index.html", "FRAME"),
        );
        assert_eq!(
            candidates(&json::parse(&list).unwrap(), &GTA_WORLD),
            ["/devtools/page/FRAME", "/devtools/page/ROOT"]
        );
        assert!(candidates(&Value::Null, &GTA_WORLD).is_empty());
    }

    #[test]
    fn the_frame_is_found_wherever_it_is_nested() {
        let tree = json::parse(
            r#"{"frame":{"id":"R","url":"nui://game/ui/root.html"},"childFrames":[
                {"frame":{"id":"A","url":"https://cfx-nui-chat/index.html"}},
                {"frame":{"id":"B","url":"about:blank"},"childFrames":[
                    {"frame":{"id":"C","url":"https://cfx-nui-client/web/index.html"}}]}]}"#,
        )
        .unwrap();
        assert_eq!(find_frame(&tree, GTA_WORLD.frame).unwrap().0, "C");
        assert_eq!(find_frame(&tree, "https://cfx-nui-client.evil/"), None);
    }
}
