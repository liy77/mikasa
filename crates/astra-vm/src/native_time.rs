//! Supported direct-native clock operations. Private spellings cannot be parsed
//! from source; the CLI seals only named imports of the public time library.
use crate::native_ir::Scalar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum TimeOp {
    NowSecs,
    NowMs,
    NowNanos,
    MonoMs,
    MonoNanos,
    SleepSecs,
    SleepMs,
    SleepNanos,
    Nonnegative,
}

impl TimeOp {
    pub(crate) const ALL: [Self; 9] = [
        Self::NowSecs,
        Self::NowMs,
        Self::NowNanos,
        Self::MonoMs,
        Self::MonoNanos,
        Self::SleepSecs,
        Self::SleepMs,
        Self::SleepNanos,
        Self::Nonnegative,
    ];

    pub(crate) fn export(self) -> &'static str {
        match self {
            Self::NowSecs => "now_secs",
            Self::NowMs => "now_ms",
            Self::NowNanos => "now_nanos",
            Self::MonoMs => "mono_ms",
            Self::MonoNanos => "mono_nanos",
            Self::SleepSecs => "sleep_secs",
            Self::SleepMs => "sleep_ms",
            Self::SleepNanos => "sleep_nanos",
            Self::Nonnegative => "__astra_time_nonnegative",
        }
    }

    pub(crate) fn private(self) -> &'static str {
        match self {
            Self::NowSecs => "<native time now secs>",
            Self::NowMs => "<native time now ms>",
            Self::NowNanos => "<native time now nanos>",
            Self::MonoMs => "<native time mono ms>",
            Self::MonoNanos => "<native time mono nanos>",
            Self::SleepSecs => "<native time sleep secs>",
            Self::SleepMs => "<native time sleep ms>",
            Self::SleepNanos => "<native time sleep nanos>",
            Self::Nonnegative => "<native time nonnegative>",
        }
    }

    pub(crate) fn from_private(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.private() == name)
    }

    pub(crate) fn is_sleep(self) -> bool {
        matches!(self, Self::SleepSecs | Self::SleepMs | Self::SleepNanos)
    }

    pub(crate) fn is_wall(self) -> bool {
        matches!(self, Self::NowSecs | Self::NowMs | Self::NowNanos)
    }

    pub(crate) fn is_mono(self) -> bool {
        matches!(self, Self::MonoMs | Self::MonoNanos)
    }

    pub(crate) fn effectful(self) -> bool {
        self != Self::Nonnegative
    }

    pub(crate) fn signature(self) -> (&'static [Scalar], Scalar) {
        if self.is_sleep() {
            (&[Scalar::Int], Scalar::Unit)
        } else if self == Self::Nonnegative {
            (&[Scalar::Int], Scalar::Int)
        } else {
            (&[], Scalar::Int)
        }
    }
}

pub(crate) fn signature(name: &str) -> Option<(&'static [Scalar], Scalar)> {
    TimeOp::from_private(name).map(TimeOp::signature)
}
