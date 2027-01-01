use std::collections::HashMap;

macro_rules! says {
    ($($name:ident = $text:literal;)*) => {
        $(pub const $name: &str = $text;)*
        const ALL: &[(&str, &str)] = &[$((stringify!($name), $text)),*];
    };
}

says! {
    PAUSED = "remote access is paused on that computer";
    BLOCKED = "that computer blocked this one";
    NO_ANSWER = "nobody answered on that computer";
    REFUSED = "the owner did not allow it";
    TRY_LATER = "the owner refused several requests, try again later";
    BUSY = "that computer is busy with another request";
    NO_PASSWORD = "that computer has no access password";
    TOO_MANY_PASSWORDS = "too many wrong passwords, try again in ten minutes";
    YOU_FINISHED = "you finished";
    THEY_FINISHED = "the other side finished";
    OWNER_ENDED = "the owner of that computer ended the session";
    OWNER_PAUSED = "the owner paused remote access";
    IDLE = "nobody used the session for a while";
    LOST = "connection lost";
    SILENT = "that computer stopped answering";
    UNEXPECTED = "unexpected data";
    NOT_FOUND = "that computer was not found on this network";
    THIS_ONE = "this is the computer you are using";
    ADDRESS = "type an address such as 192.168.0.10";
    OFFER_GONE = "that computer is not offering its screen anymore";
    SESSION_OVER = "that session is over";
    NOT_ALLOWED = "that computer did not allow this";
    NOT_IN_SESSION = "the owner did not allow this in the session";
    NO_RECORDING = "the owner did not allow recording";
    RECORD_LATER = "recording starts once the video is running";
    NOTHING_RECORDED = "nothing was recorded, the picture did not change";
    NEEDS_ADMIN = "open OmniGet as administrator on that computer to block its keyboard and mouse";
    OLD_WINDOWS = "hiding the screen needs Windows 10 version 2004 or newer";
    ACCOUNT_POWER = "this Windows account may not restart the computer";
    CARD_UNKNOWN = "the network card of that computer is not known yet";
    NO_COPIED_FILES = "there are no files in the clipboard";
    SHORT_PASSWORD = "use at least 8 characters";
    PASSWORD_FIRST = "choose an access password first";
    WRONG_CODE = "that code does not match, check the clock of the phone";
    NOT_PRINTED = "no printer here accepted this file";
    NOBODY_PRINTS = "no program here prints this kind of file, try a PDF or an image";
    ONLY_FILES = "choose a file, not a folder";
    OWN_FOLDER = "this is the folder where OmniGet keeps its keys, and it stays on this computer";
    ALREADY_SYNCING = "this project is already syncing";
    FOLDER_TWICE = "this folder already syncs with that computer";
    CHOOSE_COMPUTER = "choose a computer you already connected to";
    CHOOSE_REMOTE = "choose the folder on the other computer";
    WHOLE_DISK = "choose a project folder, not a whole disk or the home folder";
    GIT_BUSY = "git is in the middle of another operation in that folder";
    GIT_STAGED = "there are staged changes, commit or unstage them first";
    NO_CALL_BACK = "that computer did not answer";
    NUMBER_CHANGED = "the other computer changed its half of the number";
    PASSWORD_UNKNOWN = "the other computer does not know the password";
    NO_WAKE = "no network accepted the wake-up packet";
    NO_SOUND = "this system does not let apps hear what it plays";
    NOT_HIDDEN = "the screen could not be hidden";
    CANNOT_HIDE = "this system does not let the screen be hidden";
    CANNOT_BLOCK = "blocking the keyboard and mouse works on Windows";
    BLOCK_LIFTED = "someone pressed Ctrl+Alt+Del there, so its keyboard and mouse work again";
    ONLY_HERE = "only someone at this computer can change this, wait a moment without the remote mouse and keyboard";
    SCREEN_GONE = "that screen is not connected anymore";
    SIZE_REFUSED = "that screen did not accept this resolution";
    MAC_INPUT = "macOS Accessibility permission is required to use the mouse and keyboard";
    MAC_SCREEN = "macOS Screen Recording permission is required to show this screen";
    MAC_NETWORK = "macOS is not letting OmniGet use the local network, allow it in System Settings > Privacy & Security > Local Network";
    WAYLAND = "this Linux session uses Wayland, which does not let apps show or control the screen";
    WINDOWS_GUARDED = "Windows blocked the input, usually because a protected window is in front";
    CHANGED = "changed while syncing";
    BAD_NAME = "this name cannot be used on this computer";
    NETWORK_PATH = "a network address can only be opened by someone at that computer";
    HIDDEN_REPOSITORY = "this file would turn the folder into a hidden Git repository";
    ONE_WAY = "this project goes one way only";
    GIT_MISSING = "git is not installed, only the files are copied";
    GIT_UNREADABLE = "the git repository could not be read";
    GIT_INSIDE = "this folder is part of a larger repository, only the files are copied";
    GIT_NONE = "there is no git repository";
    GIT_EMPTY = "the repository has no commits yet";
    GIT_SHALLOW = "this copy of the repository has no full history";
    GIT_CHANGED = "the repository changed meanwhile";
    GIT_CUT = "the git history did not arrive complete";
    HELPER_BUSY = "the AI is still working on the last request";
    REQUEST_GONE = "that request is not waiting anymore";
    NO_PROJECT = "there is no project with that name";
    LINKS_STAY = "links are not copied";
    EMPTY_STAYS = "empty folders are not copied";
    NAME_UNREADABLE = "this name cannot be read";
    SAME_NAME = "another file here has the same name with different capital letters";
    NO_SCREEN = "that computer is not showing any screen right now";
    NEEDS_FULL_CONTROL = "turn on full control on that computer to use this";
    APP_FIRST = "OmniGet is open on that computer but did not answer";
    NOT_CHANGED = "nothing changed, because the question of Windows was not answered with yes";
    NO_PROGRAM = "the full control program could not be downloaded, check the internet connection";
    HISTORY_STAYS = "this folder has its own git repository, whose history is not copied, sync it as its own project";
}

pub fn key(text: &str) -> Option<String> {
    ALL.iter()
        .find(|(_, said)| *said == text)
        .map(|(name, _)| name.to_ascii_lowercase())
}

pub fn sentences() -> HashMap<&'static str, String> {
    ALL.iter()
        .map(|(name, said)| (*said, name.to_ascii_lowercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sentence_has_a_translation() {
        let english =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/lib/i18n/en.json");
        let english: serde_json::Value =
            serde_json::from_slice(&std::fs::read(english).unwrap()).unwrap();
        let missing: Vec<String> = ALL
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .filter(|name| !english["computers"]["says"][name].is_string())
            .collect();
        assert!(
            missing.is_empty(),
            "add computers.says to en.json: {missing:?}"
        );
    }

    #[test]
    fn a_sentence_leads_back_to_its_key() {
        assert_eq!(key(PAUSED).as_deref(), Some("paused"));
        assert_eq!(key("something new"), None);
    }
}
