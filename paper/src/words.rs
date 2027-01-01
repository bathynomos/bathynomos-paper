//! What the interface says, in each language that it speaks. The words that the
//! applications share are in `docs/interface.md`.

use std::time::Duration;

use bathynomos_reader_core::naming::{Kind, Name};
use bathynomos_reader_core::novel::PAGES;
use bathynomos_reader_core::shelf::Progress;
use jiff::civil::Date;

use crate::audio;
use crate::zones::Region;

const ENGLISH_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const FRENCH_DAYS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const FRENCH_MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    English,
    French,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::French];

    /// As those who read it call it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
        }
    }

    /// Of a locale, as the system writes it.
    pub fn of_locale(locale: &str) -> Self {
        if locale.starts_with("fr") {
            Self::French
        } else {
            Self::English
        }
    }

    /// The time zone of most of those who read it, if there is one.
    pub const fn likely_zone(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::French => Some("Europe/Paris"),
        }
    }

    pub const fn words(self) -> &'static Words {
        match self {
            Self::English => &ENGLISH,
            Self::French => &FRENCH,
        }
    }
}

macro_rules! words {
    ($($name:ident: $english:literal, $french:literal;)*) => {
        pub struct Words {
            language: Language,
            $(pub $name: &'static str,)*
        }

        const ENGLISH: Words = Words {
            language: Language::English,
            $($name: $english,)*
        };

        const FRENCH: Words = Words {
            language: Language::French,
            $($name: $french,)*
        };
    };
}

words! {
    home: "Home", "Accueil";
    resume: "Continue reading", "Reprendre";
    resume_listening: "Continue listening", "Reprendre";
    downloads: "Downloads", "Téléchargements";
    to_download: "To download", "À télécharger";
    whole_downloads: "Downloaded", "Téléchargés";
    nothing_to_download: "Nothing to download", "Rien à télécharger";
    nothing_downloaded: "Nothing downloaded yet", "Rien n’est encore téléchargé";
    under_way_now: "Under way", "En cours";
    comes_next: "Next", "À suivre";
    pause_all: "Pause all", "Tout mettre en pause";
    go_on_with_all: "Resume all", "Tout reprendre";
    paused: "Paused", "En pause";
    do_first: "Do this one first", "Faire celui-ci d’abord";
    pause: "Pause", "Mettre en pause";
    go_on: "Resume", "Reprendre";
    give_up: "Remove", "Retirer";
    search: "Search for a series", "Rechercher une série";
    library: "Library", "Bibliothèque";
    recently_added: "Recently added", "Ajoutés récemment";
    everything: "All", "Tout";
    mangas: "Manga", "Mangas";
    comics: "Comics", "Comics";
    novels: "Novels", "Romans";
    authors: "Authors", "Auteurs";
    unknown_author: "Unknown author", "Auteur inconnu";
    show: "Show", "Afficher";
    filter: "Filter", "Filtrer";
    under_way: "Started", "En cours";
    // Of several books.
    those_unread: "Unread", "Non lus";
    those_finished: "Finished", "Lus";
    unread: "Not read yet", "Pas encore lu";
    all_read: "All read", "Tout lu";
    sort_by: "Sort by", "Trier par";
    by_author: "Author", "Auteur";
    by_title: "Title", "Titre";
    by_arrival: "Date added", "Ajout";
    by_reading: "Last opened", "Lecture";
    go_to_letter: "Go to a letter", "Aller à une lettre";
    audio: "Audio", "Audio";
    audiobooks: "Audiobooks", "Livres audio";
    listen: "Listen", "Écouter";
    music: "Music", "Musique";
    shuffle: "Shuffle", "Au hasard";
    by_artist: "Artist", "Artiste";
    songs_heard: "Songs", "Morceaux";
    end_of_song: "End of the song", "Fin du morceau";
    how_to_hear: "Copy your music to the “music” folder.",
        "Copiez votre musique dans le dossier «\u{a0}music\u{a0}».";
    how_to_listen: "Copy your audiobooks to the “audiobooks” folder.",
        "Copiez vos livres audio dans le dossier «\u{a0}audiobooks\u{a0}».";
    no_audiobook: "No audiobook", "Aucun livre audio";
    no_music: "No music", "Aucune musique";
    link_jellyfin: "Link your Jellyfin server,", "Reliez votre serveur Jellyfin,";
    link_audiobookshelf: "Link your Audiobookshelf server,",
        "Reliez votre serveur Audiobookshelf,";
    or_copy_audiobooks: "or copy your audiobooks to the “audiobooks” folder.",
        "ou copiez vos livres audio dans le dossier «\u{a0}audiobooks\u{a0}».";
    or_copy_music: "or copy your music to the “music” folder.",
        "ou copiez votre musique dans le dossier «\u{a0}music\u{a0}».";
    server_silent: "The server isn’t answering", "Le serveur ne répond pas";
    search_audiobooks: "Search the audiobooks", "Rechercher un livre audio";
    search_music: "Search the music", "Rechercher dans la musique";
    chapters: "Chapters", "Chapitres";
    timer: "Timer", "Minuterie";
    timer_off: "Off", "Désactivée";
    end_of_chapter: "End of the chapter", "Fin du chapitre";
    volume_of_sound: "Volume", "Volume";
    no_sound: "The sound cannot be played", "Le son ne peut pas être joué";
    unreadable_sound: "This file cannot be played", "Ce fichier ne peut pas être lu";
    unsupported_sound: "Unknown format: convert it to MP3", "Format inconnu : convertissez-le en MP3";
    settings: "Settings", "Paramètres";
    close: "Close", "Fermer";
    back: "Back", "Retour";
    cancel: "Cancel", "Annuler";
    read: "Read", "Lire";
    finished: "Finished", "Lu";
    loading: "Loading…", "Chargement…";
    counting_pages: "Counting pages…", "Calcul des pages…";
    wifi: "Wi-Fi", "Wi-Fi";
    wifi_settings: "Wi-Fi settings", "Paramètres Wi-Fi";
    bluetooth_settings: "Bluetooth settings", "Paramètres Bluetooth";
    no_known_network: "No known network nearby", "Aucun réseau connu à proximité";
    no_known_device: "No known device", "Aucun appareil connu";
    is_off: "Off", "Désactivé";
    is_on: "On", "Activé";
    bluetooth: "Bluetooth", "Bluetooth";
    not_turned_on: "Could not turn on", "Activation impossible";
    test_sound: "Test the sound", "Tester le son";
    disconnect: "Disconnect", "Déconnecter";
    connected: "Connected", "Connecté";
    not_connected: "Not connected", "Pas connecté";
    saved: "Saved", "Enregistré";
    not_supported: "Not supported", "Pas pris en charge";
    not_joined: "Could not connect", "Connexion impossible";
    search_now: "Search", "Rechercher";
    searching: "Searching…", "Recherche…";
    no_network: "No network was found.", "Aucun réseau trouvé.";
    no_device: "No device was found.", "Aucun appareil trouvé.";
    patience: "Sleep", "Mise en veille";
    date_and_time: "Date and time", "Date et heure";
    network_time: "Set automatically", "Régler automatiquement";
    time_zone: "Time zone", "Fuseau horaire";
    zone_of_device: "That of the device", "Celui de l’appareil";
    zone_question: "Which time zone are you in?", "Quel est votre fuseau horaire\u{a0}?";
    choose_zone: "Choose a city", "Choisir une ville";
    not_now: "Not now", "Pas maintenant";
    time: "Time", "Heure";
    day_and_month: "Day and month", "Jour et mois";
    year: "Year", "Année";
    other_network: "Other network", "Autre réseau";
    join: "Connect", "Se connecter";
    forget: "Forget", "Oublier";
    ask_network: "What is the network called?", "Comment s’appelle le réseau\u{a0}?";
    password_or_none: "Leave it empty if the network has none.",
        "Laissez vide si le réseau n’en a pas.";
    asleep: "Asleep", "En veille";
    on_computer: "Connected to the computer", "Connectée à l’ordinateur";
    eject_to_go_on: "Eject it there to go on reading",
        "Éjectez-la depuis l’ordinateur pour reprendre";
    checking_books: "Checking the books", "Vérification des livres";
    contents: "Contents", "Sommaire";
    text: "Font and size", "Police et taille";
    typeface: "Typeface", "Police";
    size: "Size", "Taille";
    margins: "Margins", "Marges";
    narrow: "Narrow", "Étroites";
    medium: "Medium", "Moyennes";
    wide: "Wide", "Larges";
    spacing: "Line spacing", "Interligne";
    tight: "Tight", "Serré";
    normal: "Normal", "Normal";
    loose: "Loose", "Aéré";
    theme: "Theme", "Thème";
    light: "Light", "Clair";
    dark: "Dark", "Sombre";
    page_number: "Page number", "Numéro de page";
    zoom: "Zoom", "Zoom";
    whole_page: "Whole page", "Page entière";
    one_page: "One page", "Une page";
    two_pages: "Two pages", "Deux pages";
    strip: "Strip", "Défilement";
    right_to_left: "Right to left", "De droite à gauche";
    left_to_right: "Left to right", "De gauche à droite";
    view: "View", "Affichage";
    pages: "Pages", "Pages";
    direction: "Reading direction", "Sens de lecture";
    pairs: "Side by side", "Côte à côte";
    shift: "Shift by one page", "Décaler d’une page";
    read_on: "Read on", "Lire la suite";
    close_book: "Close the book", "Fermer le livre";
    download: "Download", "Télécharger";
    next_three: "The next 3", "Les 3 prochains";
    all_unread: "All unread", "Tous les non lus";
    whole_series: "The whole series", "Toute la série";
    cancel_download: "Cancel the download", "Annuler le téléchargement";
    cancel_downloads: "Cancel the downloads", "Annuler les téléchargements";
    remove_download: "Remove the download", "Supprimer le téléchargement";
    remove_downloads: "Remove the downloads", "Supprimer les téléchargements";
    remove: "Remove", "Supprimer";
    copied: "Downloaded", "Téléchargé";
    waiting: "Waiting", "En attente";
    copy_failed: "Not downloaded", "Non téléchargé";
    no_room: "Not enough space", "Pas assez d’espace";
    mark_read: "Mark as read", "Marquer comme lu";
    mark_unread: "Mark as unread", "Marquer comme non lu";
    nothing_matches: "Nothing matches.", "Rien ne correspond.";
    nothing_on_device: "Nothing on the device.", "Rien sur l’appareil.";
    nothing_here: "There is nothing to read here yet.",
        "Il n’y a encore rien à lire ici.";
    nothing_to_read: "Nothing to read yet", "Rien à lire pour l’instant";
    nothing_started: "Nothing under way", "Aucune lecture en cours";
    how_to_start: "Copy your books to the “books” folder, or link a server.",
        "Copiez vos livres dans le dossier «\u{a0}books\u{a0}», ou reliez un serveur.";
    link_server: "Link a comic server", "Relier un serveur de BD";
    unreachable: "The comic server isn't answering.", "Le serveur de BD ne répond pas.";
    check_server: "Check that it is turned on, and on the same network.",
        "Vérifiez qu’il est allumé, et sur le même réseau.";
    sign_in_again: "The comic server asks you to sign in again.",
        "Le serveur de BD vous demande de vous reconnecter.";
    went_wrong: "Something went wrong with your comics.",
        "Un problème est survenu avec vos BD.";
    sign_in: "Sign in", "Se connecter";
    try_again: "Try again", "Réessayer";
    original: "Original interface of the e-reader", "Interface d’origine de la liseuse";
    original_question: "Go back to the original interface?",
        "Revenir à l’interface d’origine\u{a0}?";
    go_back: "Go back", "Revenir";
    power: "Power", "Alimentation";
    sleep: "Sleep", "Veille";
    restart: "Restart", "Redémarrer";
    restart_question: "Restart the e-reader?", "Redémarrer la liseuse\u{a0}?";
    restarting: "Restarting…", "Redémarrage…";
    start: "Open Paper as the e-reader starts", "Ouvrir Paper au démarrage";
    start_question: "Open Paper as the e-reader starts?", "Ouvrir Paper au démarrage ?";
    start_detail: "The e-reader will open Paper directly, without its original interface. This adds a file to its system and has been little tried: an e-reader that no longer starts may be impossible to repair.",
        "La liseuse s’allumera directement sur Paper, sans passer par son interface d’origine. Cela ajoute un fichier à son système et a été peu essayé\u{a0}: une liseuse qui ne démarre plus peut être impossible à réparer.";
    enable: "Turn on", "Activer";
    no_start: "The start could not be changed", "Le démarrage n’a pas pu être changé";
    needs_charge: "Charge it above 50%, then try again.", "Chargez-la à plus de 50 %, puis réessayez.";
    needs_room: "There is not enough space in its system.", "Il n’y a pas assez de place dans son système.";
    system_refuses: "Restart the e-reader, then try again.", "Redémarrez-la, puis réessayez.";
    uninstall: "Uninstall", "Désinstaller";
    uninstall_paper: "Uninstall Paper", "Désinstaller Paper";
    uninstall_question: "Uninstall Paper?", "Désinstaller Paper ?";
    uninstall_detail: "Your books, audiobooks and music stay on the e-reader. Your settings, your places and the downloads are erased, and it restarts with its original interface.",
        "Vos livres, vos livres audio et votre musique restent sur la liseuse. Vos réglages, vos avancements et les téléchargements sont effacés, et elle redémarre sur son interface d’origine.";
    removing: "Uninstalling…", "Désinstallation…";
    turn_off: "Power off", "Éteindre";
    turn_off_question: "Power off the e-reader?", "Éteindre la liseuse\u{a0}?";
    // These stay on the ink for as long as the device is off.
    empty_battery: "The battery is empty", "La batterie est vide";
    turned_off: "The e-reader is off", "La liseuse est éteinte";
    wifi_question: "Turn on Wi-Fi to continue?", "Activer le Wi-Fi pour continuer\u{a0}?";
    turn_on: "Turn on", "Activer";
    no_wifi: "The Wi-Fi did not connect", "Le Wi-Fi ne s’est pas connecté";
    choose_network: "Choose a network", "Choisir un réseau";
    display: "Display", "Écran";
    brightness: "Brightness", "Luminosité";
    warmth: "Warmth", "Chaleur";
    locale: "Language and region", "Langue et région";
    of_interface: "Language", "Langue";
    system: "System", "Système";
    about: "About", "À propos";
    free_space: "Free space", "Espace libre";
    licence: "Licence", "Licence";
    source_code: "Source code", "Code source";
    sign_out: "Sign out", "Se déconnecter";
    sign_out_detail: "The downloads are removed.", "Les téléchargements seront supprimés.";
    sign_out_detail_places: "Your place in each book and the downloads are removed.",
        "Votre page dans chaque livre et les téléchargements seront supprimés.";
    places_question: "Where do you want to resume?", "D’où voulez-vous reprendre\u{a0}?";
    at_the_start: "At the start", "Au début";
    at_the_end: "At the end", "À la fin";
    damaged: "This book is damaged", "Ce livre est endommagé";
    page_missing: "This page cannot be read.", "Cette page est illisible.";
    cannot_open: "This book cannot be opened", "Impossible d’ouvrir ce livre";
    unsupported: "Its file is protected, or of a kind that is not supported.",
        "Son fichier est protégé, ou d’un type non pris en charge.";
    refused: "Your account on the server cannot read it.",
        "Votre compte sur le serveur n’y a pas accès.";
    in_a_moment: "Try again in a moment.", "Réessayez dans un instant.";
    servers: "Servers", "Serveurs";
    open: "Open", "Ouvrir";
    link_a_server: "Link a server", "Relier un serveur";
    rename: "Rename", "Renommer";
    change_account: "Change account", "Changer de compte";
    reconnect: "Sign in again", "Se reconnecter";
    connected_at_home: "Connected at home", "Connecté à la maison";
    connected_away: "Connected away from home", "Connecté loin de la maison";
    connected_by_tailscale: "Connected through Tailscale", "Connecté par Tailscale";
    address: "Address", "Adresse";
    address_home: "Address at home", "Adresse à la maison";
    address_away: "Address away from home", "Adresse loin de la maison";
    name_on_tailscale: "Name on Tailscale", "Nom sur Tailscale";
    ask_name_on_tailscale: "What is this e-reader called on Tailscale?",
        "Comment s’appelle cette liseuse sur Tailscale\u{a0}?";
    tailscale_unknown: "Edit this address to link Tailscale again.",
        "Modifiez cette adresse pour relier Tailscale à nouveau.";
    account: "Account", "Compte";
    name: "Name", "Nom";
    add: "Add", "Ajouter";
    modify: "Edit", "Modifier";
    change: "Change", "Changer";
    ask_home: "What is the address of this server at home?",
        "Quelle est l’adresse de ce serveur à la maison\u{a0}?";
    home_detail: "Such as 192.168.1.5. Leave it empty if there is none.",
        "Par exemple 192.168.1.5. Laissez vide s’il n’en a pas.";
    ask_away: "What is the address of this server away from home?",
        "Quelle est l’adresse de ce serveur loin de la maison\u{a0}?";
    away_detail: "The one on Tailscale, for example. Leave it empty if there is none.",
        "Celle de Tailscale, par exemple. Laissez vide s’il n’en a pas.";
    another_server: "The server at this address doesn’t know your account.",
        "Le serveur à cette adresse ne connaît pas votre compte.";
    link_tailscale: "Link Tailscale", "Relier Tailscale";
    link_tailscale_detail: "Point your phone at this code, then accept this e-reader.",
        "Visez ce code avec votre téléphone, puis acceptez cette liseuse.";
    or_open: "Or open this page:", "Ou ouvrez cette page\u{a0}:";
    awaiting_you: "Waiting for you to accept…", "En attente de votre accord…";
    tailscale_failed: "Tailscale could not be installed or linked. Check the Wi-Fi, then try again.",
        "Tailscale n’a pas pu être installé ou relié. Vérifiez le Wi-Fi, puis réessayez.";
    not_answering: "Not answering", "Ne répond pas";
    in_trouble: "In trouble", "En difficulté";
    reading: "Reading", "Lecture";
    cover_first: "Cover when a book is resumed", "Couverture en reprenant un livre";
    chapter_line: "Chapters in the menu", "Chapitres dans le menu";
    book_line: "Progress under the page", "Avancement sous la page";
    update: "Update", "Mise à jour";
    update_now: "Update", "Mettre à jour";
    newest: "There is no newer version.", "Il n’y a pas de version plus récente.";
    update_not_found: "The search failed. Check the Wi-Fi, then try again.",
        "La recherche a échoué. Vérifiez le Wi-Fi, puis réessayez.";
    update_failed: "The new version could not be installed. Check the Wi-Fi, then try again.",
        "La nouvelle version n’a pas pu être installée. Vérifiez le Wi-Fi, puis réessayez.";
    printed: "Pages of the printed book", "Pages du livre imprimé";
    keep_history: "Keep my history", "Garder l’historique";
    erase_history: "Erase history", "Effacer l’historique";
    erase_question: "Erase history?", "Effacer l’historique\u{a0}?";
    erase: "Erase", "Effacer";
    link: "Link", "Relier";
    ask_address: "What is the address of your server?",
        "Quelle est l’adresse de votre serveur\u{a0}?";
    ask_name: "What is the name of your account?", "Quel est le nom de votre compte\u{a0}?";
    ask_server_name: "What do you want to call this server?",
        "Comment voulez-vous appeler ce serveur\u{a0}?";
    ask_password: "What is the password?", "Quel est le mot de passe\u{a0}?";
    address_detail: "Komga, Kavita, Jellyfin, Audiobookshelf or OPDS, such as 192.168.1.5.",
        "Komga, Kavita, Jellyfin, Audiobookshelf ou OPDS, par exemple 192.168.1.5.";
    no_answer: "Nothing answers at this address.", "Rien ne répond à cette adresse.";
    untrusted: "The certificate of this server cannot be trusted.",
        "Le certificat de ce serveur n’est pas fiable.";
    no_server: "There is no server of comics or novels at this address.",
        "Il n’y a pas de serveur de BD ou de romans à cette adresse.";
    too_old: "This server is too old. Its owner can update it.",
        "Ce serveur est trop ancien. Son propriétaire peut le mettre à jour.";
    wrong_password: "The name or the password is wrong.",
        "Le nom ou le mot de passe est incorrect.";
    server_failed: "Something went wrong on the server. Try again.",
        "Le serveur a rencontré un problème. Réessayez.";
    connecting: "Connecting…", "Connexion…";
    space: "Space", "Espace";
    done: "Done", "OK";
    letters: "abc", "abc";
}

/// Spaces where a line may not end.
const NO_BREAK: char = '\u{a0}';

impl Words {
    /// Where a book was left.
    pub fn left_at(&self, progress: Progress, is_novel: bool) -> String {
        if progress.finished {
            return self.at_the_end.to_owned();
        }
        if progress.page == 0 {
            return self.at_the_start.to_owned();
        }
        if !is_novel {
            return format!("Page {}", self.number(progress.page + 1));
        }
        let share = (progress.page * 100 / (PAGES - 1)).clamp(1, 100);
        let share = self.percent(share as u8);
        match self.language {
            Language::English => format!("At {share}"),
            Language::French => format!("À {share}"),
        }
    }

    pub fn on_this_device(&self, place: &str) -> String {
        match self.language {
            Language::English => format!("{place}, on this device"),
            Language::French => format!("{place}, sur cet appareil"),
        }
    }

    pub fn on_another_device(&self, place: &str) -> String {
        match self.language {
            Language::English => format!("{place}, on another device"),
            Language::French => format!("{place}, sur un autre appareil"),
        }
    }

    pub fn percent(&self, share: u8) -> String {
        match self.language {
            Language::English => format!("{share}%"),
            Language::French => format!("{share}{NO_BREAK}%"),
        }
    }

    /// Without its year.
    pub fn date(&self, date: Date) -> String {
        let weekday = date.weekday().to_monday_zero_offset() as usize;
        let month = date.month() as usize - 1;
        let day = date.day();
        match (self.language, day) {
            (Language::English, _) => {
                format!("{} {day} {}", ENGLISH_DAYS[weekday], ENGLISH_MONTHS[month])
            }
            (Language::French, 1) => {
                format!("{} 1er {}", FRENCH_DAYS[weekday], FRENCH_MONTHS[month])
            }
            (Language::French, _) => {
                format!("{} {day} {}", FRENCH_DAYS[weekday], FRENCH_MONTHS[month])
            }
        }
    }

    /// The thousands apart.
    pub fn number(&self, number: usize) -> String {
        let digits = number.to_string();
        let gap = match self.language {
            Language::English => ',',
            Language::French => NO_BREAK,
        };
        let mut written = String::new();
        for (at, digit) in digits.char_indices() {
            if at > 0 && (digits.len() - at).is_multiple_of(3) {
                written.push(gap);
            }
            written.push(digit);
        }
        written
    }

    /// How much a file takes, or how much is free, in decimal units, as the devices
    /// are sold.
    pub fn size_of(&self, bytes: u64) -> String {
        let [mega, giga] = match self.language {
            Language::English => ["MB", "GB"],
            Language::French => ["Mo", "Go"],
        };
        if bytes < 1_000_000_000 {
            return format!("{}{NO_BREAK}{mega}", (bytes / 1_000_000).max(1));
        }
        let point = match self.language {
            Language::English => '.',
            Language::French => ',',
        };
        let tenths = bytes / 100_000_000;
        format!("{}{point}{}{NO_BREAK}{giga}", tenths / 10, tenths % 10)
    }

    /// As the changelogs name the language.
    pub fn code(&self) -> &'static str {
        match self.language {
            Language::English => "en",
            Language::French => "fr",
        }
    }

    pub fn fetched(&self, share: u8) -> String {
        let share = self.percent(share);
        match self.language {
            Language::English => format!("Downloading: {share}"),
            Language::French => format!("Téléchargement{NO_BREAK}: {share}"),
        }
    }

    pub fn has_not_started(&self, version: &str) -> String {
        match self.language {
            Language::English => format!("Paper {version} could not start."),
            Language::French => format!("Paper {version} n’a pas pu démarrer."),
        }
    }

    pub fn is_back(&self, version: &str) -> String {
        match self.language {
            Language::English => {
                format!("Version {version} is back.")
            }
            Language::French => {
                format!("La version {version} est revenue.")
            }
        }
    }

    pub fn free(&self, bytes: u64) -> String {
        let size = self.size_of(bytes);
        match self.language {
            Language::English => format!("{size} free"),
            Language::French => format!("{size} libres"),
        }
    }

    /// Which song of an album comes, or file of a book.
    pub fn part_among(&self, kind: audio::Kind, at: usize, parts: usize) -> String {
        let place = self.place(at, parts);
        match (self.language, kind) {
            (Language::English, audio::Kind::Music) => format!("Song {place}"),
            (Language::French, audio::Kind::Music) => format!("Morceau {place}"),
            (Language::English, audio::Kind::Audiobook) => format!("File {place}"),
            (Language::French, audio::Kind::Audiobook) => format!("Fichier {place}"),
        }
    }

    /// How many of them there are already.
    pub fn parts_among(&self, kind: audio::Kind, there: usize, parts: usize) -> String {
        self.among(&self.parts(kind, there), &self.number(parts))
    }

    pub fn parts(&self, kind: audio::Kind, count: usize) -> String {
        match (self.language, kind, count) {
            (_, audio::Kind::Music, _) => self.songs(count),
            (Language::English, audio::Kind::Audiobook, 1) => "1 file".to_owned(),
            (Language::English, audio::Kind::Audiobook, _) => format!("{count} files"),
            (Language::French, audio::Kind::Audiobook, 0 | 1) => format!("{count} fichier"),
            (Language::French, audio::Kind::Audiobook, _) => format!("{count} fichiers"),
        }
    }

    /// How many pages of a book there are already.
    pub fn pages_among(&self, there: usize, pages: usize) -> String {
        self.among(&self.pages(there), &self.number(pages))
    }

    /// Leads back to this page, when its number is known.
    pub fn back_to(&self, page: Option<&str>) -> String {
        match (self.language, page) {
            (Language::English, Some(page)) => format!("Back to page {page}"),
            (Language::English, None) => "Undo the jump".to_owned(),
            (Language::French, Some(page)) => format!("Retour page {page}"),
            (Language::French, None) => "Annuler le saut".to_owned(),
        }
    }

    /// Where one is, from 1, and how many there are.
    pub fn place(&self, at: usize, of: usize) -> String {
        self.among(&self.number(at), &self.number(of))
    }

    pub fn among(&self, at: &str, of: &str) -> String {
        match self.language {
            Language::English => format!("{at} of {of}"),
            Language::French => format!("{at} sur {of}"),
        }
    }

    pub fn volume(&self, name: &Name) -> String {
        let Name {
            kind,
            number,
            title,
        } = name;
        let numbered = match (self.language, kind) {
            (_, Kind::Other) => return title.clone(),
            (_, Kind::Volume) => format!("Volume {number}"),
            (Language::English, Kind::Chapter) => format!("Chapter {number}"),
            (Language::French, Kind::Chapter) => format!("Chapitre {number}"),
        };
        match (self.language, title.as_str()) {
            (_, "") => numbered,
            (Language::English, _) => format!("{numbered}: {title}"),
            (Language::French, _) => format!("{numbered}{NO_BREAK}: {title}"),
        }
    }

    /// How many there are of what is read, in one word: a book, or its pages.
    pub fn books(&self, count: usize) -> String {
        match self.language {
            Language::English => self.counted(count, ["book", "books"]),
            Language::French => self.counted(count, ["livre", "livres"]),
        }
    }

    fn counted(&self, count: usize, [one, more]: [&str; 2]) -> String {
        let number = self.number(count);
        let is_one = match self.language {
            Language::English => count == 1,
            Language::French => count < 2,
        };
        format!("{number} {}", if is_one { one } else { more })
    }

    pub fn volumes(&self, count: usize) -> String {
        self.counted(count, ["volume", "volumes"])
    }

    pub fn series(&self, count: usize) -> String {
        match self.language {
            Language::English => self.counted(count, ["series", "series"]),
            Language::French => self.counted(count, ["série", "séries"]),
        }
    }

    /// What the button does with those that are chosen.
    pub fn download_all(&self, count: usize, are_novels: bool) -> String {
        let books = if are_novels {
            self.books(count)
        } else {
            self.volumes(count)
        };
        format!("{} {books}", self.download)
    }

    /// In what is said of a book that comes.
    pub fn time_left(&self, minutes: u64) -> String {
        let time = self.duration(minutes);
        match self.language {
            Language::English => format!("{time} left"),
            Language::French => format!("encore {time}"),
        }
    }

    /// Of all those that come.
    pub fn about_time_left(&self, minutes: u64) -> String {
        let time = self.duration(minutes);
        match self.language {
            Language::English => format!("About {time} left"),
            Language::French => format!("Encore {time} environ"),
        }
    }

    /// To a version of Paper that ran before.
    pub fn back_to_version(&self, version: &str) -> String {
        match self.language {
            Language::English => format!("Go back to {version}"),
            Language::French => format!("Revenir à la {version}"),
        }
    }

    /// How long a sound lasts, or how much of it is heard.
    pub fn clock(&self, time: Duration) -> String {
        let seconds = time.as_secs();
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes}:{seconds:02}")
        }
    }

    pub fn songs(&self, count: usize) -> String {
        match (self.language, count) {
            (Language::English, 1) => "1 song".to_owned(),
            (Language::English, _) => format!("{count} songs"),
            (Language::French, 0 | 1) => format!("{count} morceau"),
            (Language::French, _) => format!("{count} morceaux"),
        }
    }

    pub fn chapter(&self, number: usize) -> String {
        match self.language {
            Language::English => format!("Chapter {number}"),
            Language::French => format!("Chapitre {number}"),
        }
    }

    /// The time at which the sound stops, as the device seems to sleep.
    pub fn stops_at(&self, time: &str) -> String {
        match self.language {
            Language::English => format!("Stops at {time}"),
            Language::French => format!("Arrêt à {time}"),
        }
    }

    pub fn duration(&self, minutes: u64) -> String {
        match (minutes / 60, minutes % 60) {
            (0, minutes) => format!("{minutes}{NO_BREAK}min"),
            (hours, 0) => format!("{hours}{NO_BREAK}h"),
            (hours, minutes) => format!("{hours}{NO_BREAK}h{NO_BREAK}{minutes:02}"),
        }
    }

    pub fn read_among(&self, read: usize, books: usize) -> String {
        let (read, of) = (self.number(read), self.number(books));
        match (self.language, read.as_str()) {
            (Language::English, _) => format!("{read} of {of} read"),
            (Language::French, "0" | "1") => format!("{read} lu sur {of}"),
            (Language::French, _) => format!("{read} lus sur {of}"),
        }
    }

    /// The first and the last of what is seen.
    pub fn from_to(&self, first: &str, last: &str) -> String {
        match self.language {
            _ if first == last => first.to_owned(),
            Language::English => format!("{first} to {last}"),
            Language::French => format!("{first} à {last}"),
        }
    }

    pub fn pages(&self, count: usize) -> String {
        self.counted(count, ["page", "pages"])
    }

    pub fn quoted(&self, text: &str) -> String {
        match self.language {
            Language::English => format!("“{text}”"),
            Language::French => format!("«{NO_BREAK}{text}{NO_BREAK}»"),
        }
    }

    pub fn end_of(&self, book: &str) -> String {
        let book = self.quoted(book);
        match self.language {
            Language::English => format!("End of {book}"),
            Language::French => format!("Fin de {book}"),
        }
    }

    pub fn remove_download_of(&self, book: &str) -> String {
        let book = self.quoted(book);
        match self.language {
            Language::English => format!("Remove the download of {book}?"),
            Language::French => format!("Supprimer le téléchargement de {book}{NO_BREAK}?"),
        }
    }

    pub fn remove_downloads_of(&self, count: usize) -> String {
        let books = self.books(count);
        match self.language {
            Language::English => format!("Remove the download of {books}?"),
            Language::French => format!("Supprimer le téléchargement de {books}{NO_BREAK}?"),
        }
    }

    pub const fn language(&self) -> Language {
        self.language
    }

    pub const fn region(&self, region: Region) -> &'static str {
        let (english, french) = match region {
            Region::Africa => ("Africa", "Afrique"),
            Region::America => ("Americas", "Amériques"),
            Region::Antarctica => ("Antarctica", "Antarctique"),
            Region::Asia => ("Asia", "Asie"),
            Region::Atlantic => ("Atlantic Ocean", "Océan Atlantique"),
            Region::Australia => ("Australia", "Australie"),
            Region::Europe => ("Europe", "Europe"),
            Region::Indian => ("Indian Ocean", "Océan Indien"),
            Region::Pacific => ("Pacific Ocean", "Océan Pacifique"),
        };
        match self.language {
            Language::English => english,
            Language::French => french,
        }
    }

    pub fn sleep_after(&self, minutes: u8) -> String {
        match self.language {
            Language::English => format!("After {minutes} minutes"),
            Language::French => format!("Après {minutes} minutes"),
        }
    }

    pub fn password_of(&self, network: &str) -> String {
        match self.language {
            Language::English => format!("What is the password of {network}?"),
            Language::French => format!("Quel est le mot de passe de {network}{NO_BREAK}?"),
        }
    }

    pub fn connecting_to(&self, network: &str) -> String {
        match self.language {
            Language::English => format!("Connecting to {network}…"),
            Language::French => format!("Connexion à {network}…"),
        }
    }

    pub fn connected_to(&self, network: &str) -> String {
        match self.language {
            Language::English => format!("Connected to {network}"),
            Language::French => format!("Connecté à {network}"),
        }
    }

    pub fn fetching_tailscale(&self, share: u8) -> String {
        let share = self.percent(share);
        match self.language {
            Language::English => format!("Installing Tailscale: {share}"),
            Language::French => format!("Installation de Tailscale\u{a0}: {share}"),
        }
    }

    pub fn sign_out_of(&self, server: &str) -> String {
        let server = self.quoted(server);
        match self.language {
            Language::English => format!("Sign out of {server}?"),
            Language::French => format!("Se déconnecter de {server}{NO_BREAK}?"),
        }
    }

    pub fn change_account_of(&self, server: &str) -> String {
        let server = self.quoted(server);
        match self.language {
            Language::English => format!("Change the account of {server}?"),
            Language::French => format!("Changer le compte de {server}{NO_BREAK}?"),
        }
    }

    pub fn unreachable_named(&self, server: &str) -> String {
        let server = self.quoted(server);
        match self.language {
            Language::English => format!("The {server} server isn't answering."),
            Language::French => format!("Le serveur {server} ne répond pas."),
        }
    }

    pub fn sign_in_again_to(&self, server: &str) -> String {
        let server = self.quoted(server);
        match self.language {
            Language::English => format!("The {server} server asks you to sign in again."),
            Language::French => format!("Le serveur {server} vous demande de vous reconnecter."),
        }
    }

    /// An account, and the address of its server.
    pub fn person_at(&self, person: &str, host: &str) -> String {
        match (self.language, person) {
            (_, "") => host.to_owned(),
            (Language::English, _) => format!("{person}, at {host}"),
            (Language::French, _) => format!("{person}, sur {host}"),
        }
    }

    pub fn name_on(&self, server: &str, is_email: bool) -> String {
        match (self.language, is_email) {
            (Language::English, false) => format!("The one you use on {server}."),
            (Language::English, true) => format!("On {server}, it is an email address."),
            (Language::French, false) => format!("Celui que vous utilisez sur {server}."),
            (Language::French, true) => format!("Sur {server}, c’est une adresse e-mail."),
        }
    }

    pub fn low_battery(&self, level: u8) -> String {
        let level = self.percent(level);
        match self.language {
            Language::English => format!("Low battery: {level}"),
            Language::French => format!("Batterie faible{NO_BREAK}: {level}"),
        }
    }

    pub fn left_in_chapter(&self, pages: usize) -> String {
        let count = self.number(pages);
        match (self.language, pages) {
            (Language::English, 0) => "Last page of this chapter".to_owned(),
            (Language::English, 1) => "1 more page in this chapter".to_owned(),
            (Language::English, _) => format!("{count} more pages in this chapter"),
            (Language::French, 0) => "Dernière page de ce chapitre".to_owned(),
            (Language::French, 1) => "Encore 1 page dans ce chapitre".to_owned(),
            (Language::French, _) => format!("Encore {count} pages dans ce chapitre"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_each_language_does() {
        let (english, french) = (Language::English.words(), Language::French.words());
        assert_eq!(english.place(152, 1078), "152 of 1,078");
        assert_eq!(french.place(152, 1_234_078), "152 sur 1\u{a0}234\u{a0}078");
        assert_eq!(french.percent(8), "8\u{a0}%");
        assert_eq!(french.number(0), "0");
        assert_eq!(french.size_of(310_400_000), "310\u{a0}Mo");
        assert_eq!(french.free(12_450_000_000), "12,4\u{a0}Go libres");
        assert_eq!(english.size_of(1_000_000_000), "1.0\u{a0}GB");
        assert_eq!(french.pages_among(1, 190), "1 page sur 190");
        assert_eq!(Language::of_locale("fr_FR.UTF-8"), Language::French);
        assert_eq!(Language::of_locale("en_GB.UTF-8"), Language::English);
        assert_eq!(Language::of_locale(""), Language::English);
    }

    #[test]
    fn a_date_is_written_as_each_language_does() {
        let (english, french) = (Language::English.words(), Language::French.words());
        let day = jiff::civil::date(2026, 12, 29);
        assert_eq!(english.date(day), "Tuesday 29 December");
        assert_eq!(french.date(day), "mardi 29 décembre");
        let first = jiff::civil::date(2027, 8, 1);
        assert_eq!(french.date(first), "dimanche 1er août");
    }

    #[test]
    fn a_place_is_told_as_the_book_is_read() {
        let french = Language::French.words();
        let at = |page| Progress {
            page,
            ..Progress::default()
        };
        assert_eq!(french.left_at(at(0), false), "Au début");
        assert_eq!(french.left_at(at(11), false), "Page 12");
        assert_eq!(french.left_at(at(3), true), "À 1\u{a0}%");
        assert_eq!(french.left_at(at(425), true), "À 42\u{a0}%");
    }
}
