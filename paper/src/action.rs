//! What a touch does.

use bathynomos_audio_core::timer::Until;
use bathynomos_reader_core::novel::text::{Setting, Step, Text, Theme, Typeface};
use bathynomos_reader_core::reading::Display;
use bathynomos_reader_core::shelf;

use crate::audio::Kind;
use crate::choosing::Several;
use crate::clock::Part;
use crate::device::Refusal;
use crate::library::{Card, Look, Order, Shown};
use crate::words::Language;
use crate::zones::Region;

/// Of a button, or of another place on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The place only covers what is under it.
    Nothing,
    /// Opens the panel at the top of the screen, or closes it.
    Panel,
    /// Sets a gauge to where the finger is on its blocks.
    Gauge(Gauge),
    /// One step more, or one less.
    More(Gauge),
    Less(Gauge),
    Audio(Audio),
    Wifi,
    /// Turns it on or off, from the controls: a finger that stays asks for [`Action::Known`].
    Radio(Radio),
    /// Shows what is known of it, over the page.
    Known(Radio),
    Airplane,
    Sleep,
    /// Asks for the name of the device on Tailscale.
    Name,
    /// Closes the notice.
    Notice,
    /// What is at this row and this column of the page, as the state counts them.
    Choose(usize, usize),
    /// The page at this place among those of the menu.
    Top(usize),
    Tab(Tab),
    /// Shows the books of this kind only, or all of them.
    Kind(Option<shelf::Kind>),
    Shown(Shown),
    Order(Order),
    Look(Look),
    /// Shows all that is to be copied, and all that is.
    Downloads,
    /// Shows only what is on the device, or all there is.
    OnlyHere,
    /// Shows the series of the author at this place.
    Author(usize),
    /// Opens a card over the library, or closes it.
    Card(Card),
    /// Goes to those that start with it.
    Letter(char),
    /// Shows what can be done with a book.
    Options(usize),
    /// Marks a book as read, or as not read.
    Mark(usize, bool),
    /// Asks whether to leave Paper for the interface of the device.
    Quit,
    /// Asks the reader before it is done.
    Ask(Ask),
    /// What was asked is to be done.
    Agree,
    /// Closes what is open.
    Back,
    /// A side of the page that is read.
    Aside(Side),
    /// Shows the controls over the page, or takes them away.
    Controls,
    /// Enlarges the page of a comic around this place of the screen.
    Enlarge(i32, i32),
    /// The same from its menu, or back to the whole page.
    Zoom,
    WholePage,
    /// Goes to where the finger is on the slider.
    Seek,
    Contents,
    /// How the text looks.
    Text,
    Set(TextAction),
    /// Opens a page of the settings.
    Leaf(Leaf),
    Switch(Switch),
    Networks(Networks),
    Devices(Devices),
    /// Looks for a newer version, fetches it or starts it, whichever comes next.
    Update,
    /// Stops fetching it.
    NoUpdate,
    /// To the version before.
    GoBack,
    Queue(Queued),
    Pick(Pick),
    /// Turns this part of the time, up or down.
    Clock(Part, bool),
    Language(Language),
    /// By its name.
    Zone(&'static str),
    /// That of the device is kept.
    NoZone,
    /// Goes to where a zone is chosen.
    Zones,
    /// Has the device sleep after a longer time, or a shorter one.
    Patience(bool),
    /// Shows the page that is under the cover.
    Page,
    /// Goes to an entry of the contents of a novel.
    Chapter(usize),
    /// Closes the dialog without an answer.
    Dismiss,
    /// Shows how the pages of a comic can be shown, or no longer does.
    Displays,
    Display(Display),
    /// Reads the pages from the right, or from the left.
    FromRight(bool),
    /// Has other pages of a comic side by side.
    Shift,
    /// Goes back to the last page from the end of the book.
    LastPage,
    /// Goes back to the page that a jump left.
    UndoJump,
    /// The keyboard, which follows the finger by itself.
    Keyboard,
    CancelTyping,
    /// The parts of a list that does not fit on the screen.
    ListNext,
    ListPrevious,
}

/// The pages that are always one touch away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Library,
    /// Where the device plays sounds.
    Audio,
    Settings,
}

/// What the reader is asked by the device, and not about their books.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// What the power button does when it is held.
    Power,
    Restart,
    TurnOff,
    /// To open as the device starts.
    Start,
    /// It does not, after all.
    NoStart(Refusal),
    /// To remove Paper from the device.
    Removal,
    /// To take away the copies of what the page tells of.
    Copies,
    /// The Wi-Fi is off, and what they want needs it.
    Wifi,
    /// They turned it on, and it is on its way.
    Joining,
    /// It did not come.
    NoWifi,
}

/// The pages of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaf {
    Wifi,
    Bluetooth,
    Reading,
    Display,
    /// The language, and all that depends on where the reader is.
    Locale,
    Languages,
    Clock,
    /// Where the reader is, by a part of the world, then by its cities.
    Regions,
    Cities(Region),
    System,
    Update,
    About,
}

impl Leaf {
    /// The one that leads to it, but for the settings.
    pub const fn above(self) -> Option<Self> {
        match self {
            Self::Wifi
            | Self::Bluetooth
            | Self::Reading
            | Self::Display
            | Self::Locale
            | Self::System => None,
            Self::Languages | Self::Clock | Self::Regions => Some(Self::Locale),
            Self::Update | Self::About => Some(Self::System),
            Self::Cities(_) => Some(Self::Regions),
        }
    }
}

/// What can be done with the downloads. A book is told by its place among those that
/// are seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queued {
    /// Shows those that are whole, or those that are to come.
    Show(Sort),
    PauseAll(bool),
    /// Shows what can be done with this one.
    Card(usize),
    Up(usize),
    First(usize),
    Pause(usize, bool),
    GiveUp(usize),
    /// Opens the page of its series.
    Series(usize),
    /// These two are for one that is on the device: opens it, or all those of its
    /// series, or takes it away.
    Open(usize),
    Remove(usize),
}

/// What is done to pick the books of a series that are to come on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Opens the page where they are picked.
    Open,
    /// The one at this place in the series.
    Book(usize),
    Several(Several),
    /// Has those that are picked come.
    Done,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Awaited,
    Whole,
}

/// What can be done on the page of the Wi-Fi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Networks {
    Search,
    /// One that does not tell its name.
    Other,
    /// One of those that were found.
    Choose(usize),
    /// One of those that the device can join again by itself.
    Reach(usize),
    /// These two are for the one that was chosen.
    Join,
    Forget,
}

/// What can be done with what is listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audio {
    /// Shows the records of this kind.
    Kind(Kind),
    /// Opens the page of this one of those that are seen.
    Page(usize),
    /// Opens the player of this one of the audiobooks, and plays it.
    Book(usize),
    /// The same for the record whose page is open, from this chapter or this song.
    From(usize),
    /// The same for the album whose page is open, from the first song that can be heard.
    Album,
    /// Plays the songs of the album whose page is open, or all of them, in any order.
    Shuffle,
    /// Copies what the page tells of.
    Copy,
    /// Gives up its copy, which is not whole.
    NoCopy,
    /// Asks what to look for among those of the kind that is seen.
    Search,
    /// Goes to where a server is linked.
    Link,
    /// Marks it as listened to, or not.
    Mark(bool),
    /// Opens the player of what is listened to.
    Open,
    /// Plays it, or pauses.
    Turn,
    Previous,
    Next,
    /// Goes in the chapter to where the finger is.
    Seek,
    /// Shows the volume in place of the bar of the chapter, or no more.
    Volume,
    Chapters,
    Chapter(usize),
    /// Asks when the sound is to stop.
    Timer,
    Until(Option<Until>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    Wifi,
    Bluetooth,
}

/// What can be done on the page of Bluetooth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Devices {
    /// Turns Bluetooth on or off.
    Turn,
    Search,
    /// One of those that were found.
    Choose(usize),
    /// Connects one of those, or disconnects it.
    Reach(usize),
    /// These are for the one that was chosen.
    Connect,
    PlaySound,
    Disconnect,
    Forget,
}

/// What is turned on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Cover,
    Chapters,
    Line,
    NetworkTime,
    /// The numbers of the pages are those of the printed book.
    Printed,
    /// Paper opens as the device starts.
    Start,
}

/// What the reader changes by steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gauge {
    Brightness,
    Warmth,
    /// Of what is connected by Bluetooth.
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAction {
    Smaller,
    Larger,
    Typeface(Typeface),
    Margins(Step),
    Spacing(Step),
    Theme(Theme),
    Count(bool),
}

impl TextAction {
    pub fn change(self, text: &mut Text) {
        match self {
            Self::Smaller => text.change(Setting::Size, false, false),
            Self::Larger => text.change(Setting::Size, true, false),
            Self::Typeface(typeface) => text.typeface = typeface,
            Self::Margins(margins) => text.margins = margins,
            Self::Spacing(spacing) => text.spacing = spacing,
            Self::Theme(theme) => text.theme = theme,
            Self::Count(is_counted) => text.is_counted = is_counted,
        }
    }
}
