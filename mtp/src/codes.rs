//! The numbers of the protocol, as its specification names them.

macro_rules! codes {
    ($($(#[$about:meta])* $kind:ident { $($name:ident = $code:literal,)* })*) => {$(
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u16)]
        pub enum $kind { $($name = $code,)* }

        impl $kind {
            #[allow(dead_code, reason = "only what is asked by its number needs it")]
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            #[allow(dead_code, reason = "only what is asked by its number needs it")]
            pub fn of(code: u32) -> Option<Self> {
                Self::ALL.iter().copied().find(|it| u32::from(*it as u16) == code)
            }
        }
    )*};
}

codes! {
    Operation {
        GetDeviceInfo = 0x1001,
        OpenSession = 0x1002,
        CloseSession = 0x1003,
        GetStorageIds = 0x1004,
        GetStorageInfo = 0x1005,
        GetNumObjects = 0x1006,
        GetObjectHandles = 0x1007,
        GetObjectInfo = 0x1008,
        GetObject = 0x1009,
        DeleteObject = 0x100B,
        SendObjectInfo = 0x100C,
        SendObject = 0x100D,
        GetDevicePropDesc = 0x1014,
        GetDevicePropValue = 0x1015,
        MoveObject = 0x1019,
        GetPartialObject = 0x101B,
        GetObjectPropsSupported = 0x9801,
        GetObjectPropDesc = 0x9802,
        GetObjectPropValue = 0x9803,
        SetObjectPropValue = 0x9804,
        GetObjectPropList = 0x9805,
    }
    Answer {
        Ok = 0x2001,
        GeneralError = 0x2002,
        SessionNotOpen = 0x2003,
        OperationNotSupported = 0x2005,
        IncompleteTransfer = 0x2007,
        InvalidStorage = 0x2008,
        InvalidHandle = 0x2009,
        DevicePropertyNotSupported = 0x200A,
        StorageFull = 0x200C,
        AccessDenied = 0x200F,
        NoValidObjectInfo = 0x2015,
        FormatNotSupported = 0x2014,
        InvalidParent = 0x201A,
        InvalidParameter = 0x201D,
        SessionAlreadyOpen = 0x201E,
        PropertyNotSupported = 0xA801,
        GroupNotSupported = 0xA807,
        DepthNotSupported = 0xA808,
        ObjectTooLarge = 0xA809,
    }
    /// What the protocol tells of a file or a folder.
    Property {
        Storage = 0xDC01,
        Format = 0xDC02,
        Protection = 0xDC03,
        Size = 0xDC04,
        FileName = 0xDC07,
        Modified = 0xDC09,
        Parent = 0xDC0B,
        UniqueId = 0xDC41,
        Name = 0xDC44,
    }
    Format {
        File = 0x3000,
        Folder = 0x3001,
    }
}

/// The name that the computer shows for the device.
pub const FRIENDLY_NAME: u16 = 0xD402;

/// The types of the values.
pub mod kind {
    pub const U16: u16 = 0x0004;
    pub const U32: u16 = 0x0006;
    pub const U64: u16 = 0x0008;
    pub const U128: u16 = 0x000A;
    pub const TEXT: u16 = 0xFFFF;
}

impl Property {
    pub const fn kind(self) -> u16 {
        match self {
            Self::Storage | Self::Parent => kind::U32,
            Self::Format | Self::Protection => kind::U16,
            Self::Size => kind::U64,
            Self::UniqueId => kind::U128,
            Self::FileName | Self::Modified | Self::Name => kind::TEXT,
        }
    }
}
