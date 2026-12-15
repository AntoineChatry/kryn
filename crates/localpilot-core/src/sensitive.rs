//! Files that usually hold secrets (docs/DESIGN.md §4.7).
//!
//! What a tool reads is sent to the model, possibly on a remote server, and stays in the
//! session. These files are therefore read only with the user's agreement. They are
//! recognised by name only: a secret written in an ordinary file is not detected.

use std::path::Path;

/// Temporary files of LocalPilot, which may hold the new content of a secret file.
pub const TEMP_PREFIX: &str = ".localpilot-";
pub const TEMP_SUFFIX: &str = ".tmp";

const NAMES: &[&str] = &[
    ".envrc", ".npmrc", ".yarnrc.yml", ".pypirc", ".netrc", "_netrc", ".git-credentials", ".pgpass", "pgpass.conf",
    ".my.cnf", ".htpasswd", ".vault_pass", ".vault-pass", ".s3cfg", ".dockercfg", "kubeconfig", "credentials",
    "auth.json", "key.properties", "local.settings.json", "accesstokens.json", "wp-config.php",
];
/// Variables files without the usual `.env` name.
const ENV_NAMES: &[&str] = &[".dev.vars", ".flaskenv"];
const EXTENSIONS: &[&str] =
    &["pem", "key", "pfx", "p12", "p8", "ppk", "jks", "keystore", "kdbx", "gpg", "ovpn", "tfvars", "tfstate"];
/// Everything below these folders.
const FOLDERS: &[&str] = &[".git", ".ssh", ".gnupg"];
/// Files of folders that also hold ordinary files.
const FOLDER_FILES: &[(&str, &str)] = &[(".aws", "config"), (".docker", "config.json"), (".kube", "config")];
const SSH_KEYS: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
/// Beginning of the name of a data file, without `-` and `_`: "secrets.prod.yaml",
/// "serviceAccountKey.json", "client_secret_42.json".
const DATA_STEMS: &[&str] = &["secret", "credential", "serviceaccount", "clientsecret"];
const DATA_EXTENSIONS: &[&str] = &["json", "yml", "yaml", "toml", "xml", "ini", "properties", "txt"];
/// ".env.example" documents the variables, without values.
const ENV_TEMPLATES: &[&str] = &["example", "sample", "template", "dist"];
const BACKUPS: &[&str] = &["~", ".bak", ".old", ".orig", ".backup", ".save", ".swp", ".copy"];

/// Lowercase file name, without the suffixes of a backup copy.
fn base_name(rel: &Path) -> String {
    let mut name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    while let Some(short) = BACKUPS.iter().find_map(|b| name.strip_suffix(b)).filter(|s| !s.is_empty()) {
        name = short.to_owned();
    }
    name
}

/// `.env`, `.env.local`, `.env-prod`, `prod.env`…: variables that `mask_env` can hide.
pub fn is_env_file(rel: &Path) -> bool {
    let name = base_name(rel);
    if let Some(rest) = name.strip_prefix(".env") {
        let last = rest.rsplit(['.', '-', '_']).next().unwrap_or_default();
        return rest.is_empty() || (rest.starts_with(['.', '-', '_']) && !ENV_TEMPLATES.contains(&last));
    }
    name.ends_with(".env") || ENV_NAMES.contains(&name.as_str())
}

/// `rel` is a canonical path relative to the project root.
pub fn is_sensitive(rel: &Path) -> bool {
    let name = base_name(rel);
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    let compact = name.replace(['-', '_'], "");
    let folders: Vec<String> = rel
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();

    is_env_file(rel)
        || NAMES.contains(&name.as_str())
        || EXTENSIONS.contains(&ext)
        || name.ends_with(".tfvars.json")
        || (SSH_KEYS.iter().any(|k| name.starts_with(k)) && ext != "pub")
        || (DATA_EXTENSIONS.contains(&ext) && DATA_STEMS.iter().any(|s| compact.starts_with(s)))
        || compact.contains("firebaseadminsdk")
        || (name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX))
        || folders.iter().any(|f| FOLDERS.contains(&f.as_str()))
        || FOLDER_FILES.iter().any(|(f, n)| name == *n && folders.last().is_some_and(|l| l == f))
}

const MASK: &str = "<masked>";

/// What the following lines belong to.
enum Inside {
    /// A value that ends with this text.
    Until(&'static str),
    /// A value continued by a `\` at the end of the line.
    Continued,
}

/// Content of an environment file with the variable names only. Whatever is not clearly
/// a name is hidden: comments (often old values), the following lines of a value, and
/// lines that could be the end of an encoded value.
pub fn mask_env(content: &str) -> String {
    let mut out = Vec::new();
    let mut inside: Option<Inside> = None;
    for line in content.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        match inside {
            Some(Inside::Until(end)) => {
                if has_unescaped(line, end) {
                    inside = None;
                }
                continue;
            }
            Some(Inside::Continued) => {
                if !line.ends_with('\\') {
                    inside = None;
                }
                continue;
            }
            None => {}
        }
        if line.is_empty() {
            out.push(String::new());
            continue;
        }
        if line.starts_with('#') {
            out.push(format!("# {MASK}"));
            continue;
        }
        let assignment = line.strip_prefix("export ").unwrap_or(line);
        let (shown, value) = match assignment.split_once('=') {
            Some((k, v)) if is_variable_name(k.trim(), v) => (format!("{}={MASK}", k.trim()), v.trim_start()),
            _ => (MASK.into(), line),
        };
        out.push(shown);
        inside = opened_by(value);
    }
    out.join("\n")
}

/// Whether a value goes on after its first line.
fn opened_by(value: &str) -> Option<Inside> {
    if value.contains("-----BEGIN") && !value.contains("-----END") {
        return Some(Inside::Until("-----END"));
    }
    for quote in ["\"\"\"", "'''", "\"", "'", "`"] {
        if let Some(rest) = value.strip_prefix(quote) {
            return (!has_unescaped(rest, quote)).then_some(Inside::Until(quote));
        }
    }
    value.ends_with('\\').then_some(Inside::Continued)
}

/// Whether `text` contains `end`, not counting the ones after a `\`.
fn has_unescaped(text: &str, end: &str) -> bool {
    text.match_indices(end).any(|(i, _)| {
        let backslashes = text[..i].bytes().rev().take_while(|&b| b == b'\\').count();
        backslashes % 2 == 0
    })
}

fn is_variable_name(name: &str, value: &str) -> bool {
    let valid = name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !value.trim().trim_matches('=').is_empty() {
        return valid;
    }
    // "c2VjcmV0=" is the end of an encoded value as much as a variable without value:
    // only accept what is written like a variable.
    valid && !name.contains(|c: char| c.is_ascii_lowercase()) && (name.contains('_') || name.len() <= 12)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_names() {
        for p in [
            ".env", "app/.ENV.local", "prod.env", ".env-prod", ".env_local", ".env~", ".env.bak", ".envrc", ".dev.vars",
            ".git/config", ".git/hooks/x", "sub/.git/config", "certs/server.KEY", "server.key.bak", ".npmrc",
            "id_rsa", "id_rsa.bak", "id_rsa_work", "keys/id_ed25519_sk", "kubeconfig", ".kube/config", ".docker/config.json",
            "config/credentials.json", "credentials.json.bak", ".aws/config", ".aws/credentials", "secret.yaml",
            "secrets.prod.yaml", "serviceAccountKey.json", "service_account.json", "app-firebase-adminsdk-x1.json",
            "client_secret_42.apps.json", "infra/prod.tfvars", "prod.auto.tfvars.json", "terraform.tfstate.backup", "src/.localpilot-Ab12Cd.tmp",
        ] {
            assert!(is_sensitive(Path::new(p)), "{p}");
        }
        for p in [
            ".env.example", ".env.local.example", ".env.production.sample", "src/env.rs", "src/environment.ts",
            ".gitignore", ".github/workflows/ci.yml", "src/credentials.rs", "src/secrets.py", "README.md", "src/key.rs",
            "id_rsa.pub", ".docker/Dockerfile", ".aws/template.yaml", ".azure/pipelines.yml", "docs/guide.asc", "~",
        ] {
            assert!(!is_sensitive(Path::new(p)), "{p}");
        }
        assert!(is_env_file(Path::new("a/.env.production")) && !is_env_file(Path::new("a/server.pem")));
    }

    #[test]
    fn masking_never_shows_a_value() {
        let env = "\u{feff}# DB_PASSWORD=SECRET0\r\nDB_PASSWORD=SECRET1\nexport TOKEN = 'SECRET2'\n\nURL=https://u:SECRET3@h/?a=SECRET4\n\
                   MULTI=\"SECRET5\nSECRET6=SECRET7\nSECRET8\"\nPEM=-----BEGIN KEY-----\nSECRET9=\nSECRETA==\n-----END KEY-----\n\
                   SECRETB\nmy key=SECRETC\nEMPTY=\nJSON='{\"a\":\"SECRETD\"}'\nlower=SECRETE\nDATABASE_URL_OLD=";
        let out = mask_env(env);
        assert!(!out.contains("SECRET"), "{out}");
        assert_eq!(
            out,
            "# <masked>\nDB_PASSWORD=<masked>\nTOKEN=<masked>\n\nURL=<masked>\nMULTI=<masked>\nPEM=<masked>\n\
             <masked>\n<masked>\nEMPTY=<masked>\nJSON=<masked>\nlower=<masked>\nDATABASE_URL_OLD=<masked>"
        );
    }

    /// Values whose last line looks like `NAME=`.
    #[test]
    fn encoded_values_are_not_taken_for_names() {
        for (env, expected) in [
            ("JWT=\nc2VjcmV0cGFzc3dvcmQ=\nA=1", "JWT=<masked>\n<masked>\nA=<masked>"),
            ("K=\"\"\"\n-----BEGIN X-----\nc2Vj=\n-----END X-----\n\"\"\"\nA=1", "K=<masked>\nA=<masked>"),
            ("K=\n-----BEGIN X-----\nc2Vj=\n-----END X-----\nA=1", "K=<masked>\n<masked>\nA=<masked>"),
            ("CERT=abc\\\nc2Vj=\nA=1", "CERT=<masked>\nA=<masked>"),
            ("S=\"say \\\"hi\nc2Vj=\n\"\nA=1", "S=<masked>\nA=<masked>"),
            ("c2VjcmV0cGFzc3dvcmQ=", "<masked>"),
            ("JBSWY3DPEHPK3PXP====", "<masked>"),
        ] {
            assert_eq!(mask_env(env), expected, "{env}");
        }
    }
}
