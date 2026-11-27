//! Asset source: Open G HUB's own vector art, a selection of extra Lucide
//! icons, then the gpui-kit default component icons.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    pub ExtraIcons,
    [
        Mouse,
        Keyboard,
        Headphones,
        Webcam,
        Lightbulb,
        Gauge,
        SlidersHorizontal,
        LayoutGrid,
        GalleryHorizontal,
        LayoutList,
        FileCode,
        ZoomIn,
        ZoomOut,
        Maximize2,
        Minimize2,
        Captions,
        CaptionsOff,
        Usb,
        Bluetooth,
        Radio,
        Gamepad2,
        Sparkles,
        Crosshair,
        Zap,
        Power,
        Languages,
        MousePointerClick,
        CirclePlus,
        MemoryStick,
        Monitor,
        BatteryCharging,
        Rocket,
        Command,
        Camera,
        Aperture,
        Focus,
        SunMedium,
        Contrast,
        Droplet,
        RotateCcw,
        Plus,
        X,
        Star,
        Check,
        BellRing,
        Info,
        Lock,
        LockOpen,
        CircleAlert,
        Search,
        Trash,
        Copy,
        Pencil,
        FolderOpen,
        Circle,
        CircleDot,
        Timer,
        Type,
        MousePointer2,
        Music,
        Play,
        Square,
        GripVertical,
        Layers,
        Unplug,
        WifiOff,
        RefreshCw,
        LoaderCircle,
        Palette,
        Sun,
        WandSparkles,
        Undo2,
        ArrowDown,
        ArrowUp,
        CirclePlay,
        CircleStop,
        Clock,
        Repeat,
        SquareTerminal,
        ListOrdered,
        House
    ]
);

/// Open G HUB vector art, embedded at compile time.
const ART: &[(&str, &[u8])] = &[
    ("art/logo.svg", include_bytes!("../assets/art/logo.svg")),
    ("art/mouse.svg", include_bytes!("../assets/art/mouse.svg")),
    ("art/camera.svg", include_bytes!("../assets/art/camera.svg")),
    ("art/keyboard.svg", include_bytes!("../assets/art/keyboard.svg")),
    ("art/headset.svg", include_bytes!("../assets/art/headset.svg")),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = ART.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.extend(
            ART.iter()
                .filter(|(p, _)| p.starts_with(path))
                .map(|(p, _)| SharedString::from(*p)),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
