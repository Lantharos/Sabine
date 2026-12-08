use std::collections::HashMap;
use std::sync::Mutex;

use futures_util::StreamExt;
use zbus::{Connection, Proxy, fdo::PropertiesProxy};

const DESTINATION: &str = "com.lantharos.Kestrel";
const PATH: &str = "/com/lantharos/Kestrel/Appearance";
const INTERFACE: &str = "com.lantharos.Kestrel.Appearance";

/// The colors Kestrel, Luft's desktop, gives its own interface, for one of
/// its light and dark schemes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KestrelColors {
    pub primary: [u8; 3],
    pub on_primary: [u8; 3],
    pub error: [u8; 3],
    pub surface_container_lowest: [u8; 3],
    pub surface_container_high: [u8; 3],
    pub surface_container_highest: [u8; 3],
    pub on_surface: [u8; 3],
    pub on_surface_variant: [u8; 3],
    pub outline: [u8; 3],
}

impl KestrelColors {
    fn from_roles(roles: &HashMap<String, String>) -> Option<Self> {
        let role = |name: &str| roles.get(name).and_then(|hex| parse_hex(hex));
        Some(Self {
            primary: role("primary")?,
            on_primary: role("onPrimary")?,
            error: role("error")?,
            surface_container_lowest: role("surfaceContainerLowest")?,
            surface_container_high: role("surfaceContainerHigh")?,
            surface_container_highest: role("surfaceContainerHighest")?,
            on_surface: role("onSurface")?,
            on_surface_variant: role("onSurfaceVariant")?,
            outline: role("outline")?,
        })
    }
}

/// Both of Kestrel's schemes, as it last published them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct KestrelSchemes {
    pub(super) light: Option<KestrelColors>,
    pub(super) dark: Option<KestrelColors>,
}

/// Follows Kestrel's palette until the session ends. Desktops other than
/// Kestrel don't publish one, and nothing is read.
pub(super) async fn watch(
    connection: &Connection,
    schemes: &Mutex<KestrelSchemes>,
    wake: &impl Fn(),
) -> zbus::Result<()> {
    let appearance = Proxy::new(connection, DESTINATION, PATH, INTERFACE).await?;
    let properties = PropertiesProxy::new(connection, DESTINATION, PATH).await?;
    let mut changes = properties.receive_properties_changed().await?;
    loop {
        let read = KestrelSchemes {
            light: read(&appearance, "LightColors").await,
            dark: read(&appearance, "DarkColors").await,
        };
        *schemes.lock().unwrap_or_else(|error| error.into_inner()) = read;
        wake();
        if changes.next().await.is_none() {
            return Ok(());
        }
    }
}

async fn read(appearance: &Proxy<'_>, property: &str) -> Option<KestrelColors> {
    let roles = appearance
        .get_property::<HashMap<String, String>>(property)
        .await
        .ok()?;
    KestrelColors::from_roles(&roles)
}

fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}
