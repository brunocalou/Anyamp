//! The app's icons: 24-point strokes in `currentColor` (the element's text
//! color), so they follow the theme and the control around them.

use nsh_core::{element::ImageSrc, prelude::*};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Stop,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    Mute,
    Home,
    Library,
    Search,
    Playlist,
    Plus,
    Puzzle,
    Palette,
    Settings,
    Sun,
    Moon,
    Monitor,
    Trash,
    Pencil,
    Check,
    Close,
    ChevronUp,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Sidebar,
    Folder,
    Music,
    Upload,
    More,
    LogIn,
    LogOut,
    Key,
    External,
    Sparkles,
    Disc,
    Bolt,
    Expand,
    Globe,
    Info,
    Alert,
    Heart,
    HeartFilled,
    Collection,
    Lyrics,
    Refresh,
    Download,
    ListPlus,
    Queue,
    Spotify,
    YouTube,
    SoundCloud,
    AppleMusic,
    Grip,
    Minus,
    Film,
    Waves,
    Select,
    History,
    Share,
    Image,
    Radio,
}

impl Icon {
    /// The SVG body, drawn on a 24 × 24 grid.
    fn body(self) -> &'static str {
        match self {
            Icon::Play => r#"<path d="M7 4.5v15a1 1 0 0 0 1.5.86l12.5-7.5a1 1 0 0 0 0-1.72L8.5 3.64A1 1 0 0 0 7 4.5Z" fill="currentColor" stroke="none"/>"#,
            Icon::Pause => r#"<rect x="6" y="4" width="4.5" height="16" rx="1.4" fill="currentColor" stroke="none"/><rect x="13.5" y="4" width="4.5" height="16" rx="1.4" fill="currentColor" stroke="none"/>"#,
            Icon::Prev => r#"<path d="M18 19.2V4.8a.8.8 0 0 0-1.25-.66L7.5 10.9a1.3 1.3 0 0 0 0 2.2l9.25 6.76A.8.8 0 0 0 18 19.2Z" fill="currentColor" stroke="none"/><rect x="4.5" y="4.5" width="2.6" height="15" rx="1" fill="currentColor" stroke="none"/>"#,
            Icon::Next => r#"<path d="M6 4.8v14.4a.8.8 0 0 0 1.25.66l9.25-6.76a1.3 1.3 0 0 0 0-2.2L7.25 4.14A.8.8 0 0 0 6 4.8Z" fill="currentColor" stroke="none"/><rect x="16.9" y="4.5" width="2.6" height="15" rx="1" fill="currentColor" stroke="none"/>"#,
            Icon::Stop => r#"<rect x="5.5" y="5.5" width="13" height="13" rx="2.5" fill="currentColor" stroke="none"/>"#,
            Icon::Shuffle => r#"<path d="m18 14 4 4-4 4"/><path d="m18 2 4 4-4 4"/><path d="M2 18h1.973a4 4 0 0 0 3.3-1.7l5.454-8.6a4 4 0 0 1 3.3-1.7H22"/><path d="M2 6h1.972a4 4 0 0 1 3.6 2.2"/><path d="M22 18h-6.041a4 4 0 0 1-3.3-1.8l-.359-.45"/>"#,
            Icon::Repeat => r#"<path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/>"#,
            Icon::RepeatOne => r#"<path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/><path d="M11 10h1v4"/>"#,
            Icon::Volume => r#"<path d="M11 4.7 6.6 8.5H3.5a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1h3.1l4.4 3.8a.6.6 0 0 0 1-.45V5.15a.6.6 0 0 0-1-.45Z" fill="currentColor"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>"#,
            Icon::Mute => r#"<path d="M11 4.7 6.6 8.5H3.5a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1h3.1l4.4 3.8a.6.6 0 0 0 1-.45V5.15a.6.6 0 0 0-1-.45Z" fill="currentColor"/><path d="m22 9-6 6"/><path d="m16 9 6 6"/>"#,
            Icon::Home => r#"<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#,
            Icon::Library => r#"<path d="m16 6 4 14"/><path d="M12 6v14"/><path d="M8 8v12"/><path d="M4 4v16"/>"#,
            Icon::Search => r#"<circle cx="11" cy="11" r="7.5"/><path d="m21 21-4.3-4.3"/>"#,
            Icon::Playlist => r#"<path d="M21 15V6"/><path d="M18.5 18a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z"/><path d="M12 12H3"/><path d="M16 6H3"/><path d="M12 18H3"/>"#,
            Icon::Plus => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
            Icon::Puzzle => r#"<path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/>"#,
            Icon::Palette => r#"<circle cx="13.5" cy="6.5" r="1" fill="currentColor"/><circle cx="17.5" cy="10.5" r="1" fill="currentColor"/><circle cx="8.5" cy="7.5" r="1" fill="currentColor"/><circle cx="6.5" cy="12.5" r="1" fill="currentColor"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/>"#,
            Icon::Settings => r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#,
            Icon::Sun => r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#,
            Icon::Moon => r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>"#,
            Icon::Monitor => r#"<rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/>"#,
            Icon::Trash => r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>"#,
            Icon::Pencil => r#"<path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/>"#,
            Icon::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
            Icon::Close => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
            Icon::ChevronUp => r#"<path d="m18 15-6-6-6 6"/>"#,
            Icon::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
            Icon::ChevronRight => r#"<path d="m9 18 6-6-6-6"/>"#,
            Icon::ChevronLeft => r#"<path d="m15 18-6-6 6-6"/>"#,
            Icon::Sidebar => r#"<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16"/>"#,
            Icon::Folder => r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#,
            Icon::Music => r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#,
            Icon::Upload => r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5"/><path d="M12 3v12"/>"#,
            Icon::More => r#"<circle cx="12" cy="12" r="1.2" fill="currentColor"/><circle cx="19" cy="12" r="1.2" fill="currentColor"/><circle cx="5" cy="12" r="1.2" fill="currentColor"/>"#,
            Icon::LogIn => r#"<path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><path d="m10 17 5-5-5-5"/><path d="M15 12H3"/>"#,
            Icon::LogOut => r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>"#,
            Icon::Key => r#"<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>"#,
            Icon::External => r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#,
            Icon::Sparkles => r#"<path d="m12 3-1.912 5.813a2 2 0 0 1-1.275 1.275L3 12l5.813 1.912a2 2 0 0 1 1.275 1.275L12 21l1.912-5.813a2 2 0 0 1 1.275-1.275L21 12l-5.813-1.912a2 2 0 0 1-1.275-1.275L12 3Z"/>"#,
            Icon::Disc => r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="2"/>"#,
            Icon::Bolt => r#"<path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z"/>"#,
            Icon::Expand => r#"<path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="M21 3l-7 7"/><path d="M3 21l7-7"/>"#,
            Icon::Globe => r#"<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>"#,
            Icon::Info => r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#,
            Icon::Alert => r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#,
            Icon::Heart => r#"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/>"#,
            Icon::Collection => r#"<rect x="3" y="8" width="13" height="13" rx="2.5"/><path d="M7 4.5h11a2.5 2.5 0 0 1 2.5 2.5v11"/><path d="m8 12.5 5 2.5-5 2.5z" fill="currentColor"/>"#,
            Icon::Lyrics => r#"<path d="M4 6h10"/><path d="M4 11h7"/><path d="M4 16h5"/><path d="M19 5v9.5"/><circle cx="16.5" cy="15.5" r="2.5"/><path d="M19 5l2 1"/>"#,
            Icon::Refresh => r#"<path d="M20.5 12a8.5 8.5 0 1 1-2.6-6.1L20.5 8.4"/><path d="M20.5 3.5v4.9h-4.9"/>"#,
            Icon::Download => r#"<path d="M12 4v11"/><path d="m7 10 5 5 5-5"/><path d="M5 20h14"/>"#,
            Icon::HeartFilled => r#"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" fill="currentColor"/>"#,
            Icon::ListPlus => r#"<path d="M11 12H3"/><path d="M16 6H3"/><path d="M16 18H3"/><path d="M18 9v6"/><path d="M21 12h-6"/>"#,
            Icon::Queue => r#"<path d="M3 6h18"/><path d="M3 12h12"/><path d="M3 18h8"/><path d="m16 16 3 3 3-3"/><path d="M19 12v7"/>"#,
            Icon::Spotify => r#"<circle cx="12" cy="12" r="10"/><path d="M7.2 9.3c3.2-1 6.9-.7 9.6.9"/><path d="M7.9 12.5c2.6-.7 5.5-.4 7.7.8"/><path d="M8.6 15.6c2-.5 4-.3 5.7.6"/>"#,
            Icon::Grip => r#"<circle cx="9" cy="6" r="1.4" fill="currentColor" stroke="none"/><circle cx="15" cy="6" r="1.4" fill="currentColor" stroke="none"/><circle cx="9" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="15" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="9" cy="18" r="1.4" fill="currentColor" stroke="none"/><circle cx="15" cy="18" r="1.4" fill="currentColor" stroke="none"/>"#,
            Icon::Minus => r#"<path d="M5 12h14"/>"#,
            Icon::Film => r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M7 3v18"/><path d="M3 7.5h4"/><path d="M3 12h18"/><path d="M3 16.5h4"/><path d="M17 3v18"/><path d="M17 7.5h4"/><path d="M17 16.5h4"/>"#,
            Icon::Waves => r#"<path d="M2 12h2"/><path d="M6 8v8"/><path d="M10 4v16"/><path d="M14 7v10"/><path d="M18 10v4"/><path d="M22 12h-2"/>"#,
            Icon::History => r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>"#,
            Icon::Share => r#"<path d="m15 14 5-5-5-5"/><path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13"/>"#,
            Icon::Image => r#"<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>"#,
            Icon::Radio => r#"<path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/>"#,
            Icon::Select => r#"<rect width="18" height="18" x="3" y="3" rx="3"/><path d="m8 12 3 3 5-6"/>"#,
            Icon::SoundCloud => r#"<path d="M9 18h8.5a3.5 3.5 0 0 0 .4-7A5 5 0 0 0 9 9.2"/><path d="M6.5 11v7"/><path d="M4 13v5"/><path d="M1.5 15v3"/>"#,
            Icon::AppleMusic => r#"<rect width="18" height="18" x="3" y="3" rx="5"/><path d="M15 7.5 10 8.7v7.3"/><path d="M15 7.5v6.5"/><circle cx="8.6" cy="16" r="1.4"/><circle cx="13.6" cy="14" r="1.4"/>"#,
            Icon::YouTube => r#"<path d="M2.5 17a24.12 24.12 0 0 1 0-10 2 2 0 0 1 1.4-1.4 49.56 49.56 0 0 1 16.2 0A2 2 0 0 1 21.5 7a24.12 24.12 0 0 1 0 10 2 2 0 0 1-1.4 1.4 49.55 49.55 0 0 1-16.2 0A2 2 0 0 1 2.5 17"/><path d="m10 15 5-3-5-3z" fill="currentColor"/>"#,
        }
    }

    fn markup(self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
            self.body()
        )
    }
}

/// `icon` at `size` points, in the text color around it.
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg(ImageSrc::svg_markup(&icon.markup())).size(px(size)).flex_shrink_0()
}

/// An icon that changes with a signal (play / pause).
pub fn icon_bound(which: impl Fn() -> Icon + 'static, size: f32) -> Svg {
    svg(move || ImageSrc::svg_markup(&which().markup())).size(px(size)).flex_shrink_0()
}
