use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::fmt::{is_picture, slug};
use shed_ui_core::sketch::{Sketch, inline, words};
use shed_ui_core::{Access, Body};

use super::{Tool, text};
use crate::hub::Hub;
use crate::{Error, fail};

const LARGEST: u64 = 12 << 20;

pub const TOOLS: &[Tool] = &[Tool {
    name: "show_page",
    about: "Show the person a page you made, inside this thread: a diagram, a mockup, a table or a set of pictures. \
            Use it when seeing is easier than reading. Use the chart tool for plain bars and lines. The page cannot \
            send or load data, so put everything into the HTML. It can load styles, fonts, pictures and scripts \
            from public https addresses.",
    takes: || {
        json!({
            "title": {"type": "string", "description": "What it shows, in a few words"},
            "html": {"type": "string", "description":
                "HTML with inline CSS and JavaScript. It is about 700 pixels wide on a computer and 360 on a phone, \
                 as high as its content, and follows the person's light or dark theme when you use these colours: \
                 var(--bg), --card, --fg, --muted, --border, --accent, --good, --warn, --bad, --series-1 to 4"},
            "pictures": {"type": "object", "additionalProperties": {"type": "string"}, "description":
                "Picture files to put in, by name: {\"before\": \"/path/a.png\"} is used as src=\"picture:before\""},
        })
    },
    needs: &["title", "html"],
    run: show,
}];

fn picture(folder: &Path, path: &str, access: Access) -> Result<String, Error> {
    let whole = folder.join(path).canonicalize();
    let whole = whole.map_err(|e| Error(format!("{path}: {e}")))?;
    if access != Access::Full && !whole.starts_with(folder.canonicalize()?) {
        return fail(format!(
            "{path} is outside this thread's folder, which needs full access"
        ));
    }
    if !is_picture(&whole.display().to_string()) {
        return fail(format!("{path} is not a picture"));
    }
    if std::fs::metadata(&whole)?.len() > LARGEST {
        return fail(format!("{path} is too large"));
    }
    Ok(inline(path, &std::fs::read(whole)?))
}

fn show(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (title, mut html) = (text(given, "title").to_owned(), text(given, "html").to_owned());
    let seen = words(&html);
    let thread = hub.world().thread(own)?.clone();
    let folder = Path::new(&thread.cwd);
    for (name, path) in given.get("pictures").and_then(Value::as_object).into_iter().flatten() {
        let path = path.as_str().unwrap_or_default();
        html = html.replace(&format!("picture:{name}"), &picture(folder, path, thread.access)?);
    }
    if u64::try_from(html.len()).unwrap_or(u64::MAX) > LARGEST {
        return fail("The page is too large. Use fewer or smaller pictures");
    }
    let name = Some(slug(&title)).filter(|n| !n.is_empty());
    let file = hub.keep_upload(&format!("{}.html", name.unwrap_or("page".into())), html.as_bytes())?;
    let sketch = Sketch {
        title,
        file,
        words: seen,
    };
    hub.world().say(own, &|e| hub.emit(e), Body::Sketch(sketch))?;
    Ok("The person sees the page in the thread now".into())
}
