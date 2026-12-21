//! Only a new file in an XDG user folder. No model-selected program or path.
use crate::{
    supervisor::{State, Supervisor},
    tools::DocumentFolder,
};
use highdive_core::action::{Authorized, Effect};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

pub(crate) async fn destination(folder: DocumentFolder, filename: &str) -> Result<PathBuf, String> {
    if !crate::tools::valid_filename(filename) {
        return Err("Invalid document filename".into());
    }
    let key = match folder {
        DocumentFolder::Downloads => "DOWNLOAD",
        DocumentFolder::Documents => "DOCUMENTS",
    };
    let output = timeout(
        Duration::from_secs(2),
        Command::new("xdg-user-dir")
            .arg(key)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "User folder lookup timed out")?
    .map_err(|_| "xdg-user-dir is unavailable")?;
    let value = String::from_utf8(output.stdout).map_err(|_| "Unsupported user folder path")?;
    let dir = PathBuf::from(value.trim_end_matches('\n'));
    if !output.status.success()
        || !dir.is_absolute()
        || dir.parent().is_none()
        || std::env::home_dir().as_ref() == Some(&dir)
        || value.trim_end().contains(char::is_control)
    {
        return Err("The requested user folder is disabled or unavailable.".into());
    }
    Ok(dir.join(filename))
}

async fn pdf(content: &str) -> Result<Vec<u8>, String> {
    // Isolated interpreter, fixed bundled source. The document only travels on stdin.
    let mut child = Command::new("python3")
        .args(["-I", "-c", include_str!("document.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "PDF rendering requires Python 3")?;
    let mut input = child.stdin.take().ok_or("PDF renderer has no input")?;
    let output = timeout(Duration::from_secs(15), async {
        let written = input.write_all(content.as_bytes()).await;
        drop(input);
        let result = child.wait_with_output().await?;
        if result.status.success() {
            written?;
        }
        Ok::<_, io::Error>(result)
    })
    .await
    .map_err(|_| "PDF rendering timed out")?
    .map_err(|_| "PDF renderer failed")?;
    match output.status.code() {
        Some(0) if output.stdout.starts_with(b"%PDF-") && output.stdout.ends_with(b"%%EOF\n") => {
            Ok(output.stdout)
        }
        Some(2) => Err("PDF rendering requires Python Cairo, GI, Pango and Poppler tools.".into()),
        Some(3) => Err(
            "The layout does not fit. Shorten paragraphs or use smaller, consistent tables.".into(),
        ),
        Some(5) => Err("A required font is unavailable. Try a text document if permitted.".into()),
        _ => Err("PDF rendering or text verification failed. No document was published.".into()),
    }
}

pub(crate) async fn save(authorized: Authorized, stop: Supervisor) -> Result<String, String> {
    let Effect::CreateDocument { path, content } = authorized.into_action().effect else {
        return Err("Document creation was not authorized".into());
    };
    let bytes = if path.extension().is_some_and(|s| s == "pdf") {
        pdf(&content).await?
    } else {
        content.as_bytes().to_vec()
    };
    let dir = path
        .parent()
        .ok_or("Missing destination folder")?
        .to_owned();
    let staged = tokio::task::spawn_blocking(move || {
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        if std::fs::read(file.path())? != bytes {
            return Err(io::Error::other("Document mismatch"));
        }
        Ok::<_, io::Error>(file)
    })
    .await
    .map_err(|_| "Document preparation failed")?
    .map_err(|_| "Could not write and verify a new document in this folder.")?;
    // Only the foreground future can publish. A cancelled worker drops its temporary file.
    if stop.state() != State::Running {
        return Err("Stopped before creating the document.".into());
    }
    staged
        .persist_noclobber(&path)
        .map_err(|e| match e.error.kind() {
            io::ErrorKind::AlreadyExists => {
                "Destination exists. Nothing replaced. Ask before renaming."
            }
            _ => "Could not publish the new document without replacement.",
        })?;
    Ok(format!(
        "Created {}. File bytes verified; content and appearance are unchecked. To inspect, use open_file.",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires Pango, Cairo and Poppler"]
    async fn headings_follow_their_first_block_and_long_paragraphs_survive() {
        for block in [
            "Weather station ".repeat(40),
            "| Instrument | Count |\n| Compass | 4 |".into(),
        ] {
            let body = format!(
                "{}## Survey\n### Equipment\n{block}\n{}",
                "Field notes\n".repeat(26),
                "Rainfall ".repeat(1200)
            );
            let bytes = pdf(&body).await.unwrap();
            let mut reader = Command::new("pdftotext")
                .args(["-layout", "-", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            reader
                .stdin
                .take()
                .unwrap()
                .write_all(&bytes)
                .await
                .unwrap();
            let output = reader.wait_with_output().await.unwrap();
            assert!(output.status.success());
            let text = String::from_utf8(output.stdout).unwrap();
            let page = text.split('\x0c').find(|p| p.contains("Survey")).unwrap();
            assert!(page.contains("Equipment"));
            assert!(page.contains(if block.starts_with('|') {
                "Compass"
            } else {
                "Weather"
            }));
            assert_eq!(text.matches("Rainfall").count(), 1200);
        }
    }
}
