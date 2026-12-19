//! How an answer reaches the UI: it asks for a frame.

use std::fmt;
use std::sync::Arc;

/// How an answer reaches the UI. Set once on a [`crate::Runtime`].
#[derive(Clone, Default)]
pub enum Wake {
    /// Nothing is woken: the UI looks at its promises on its own schedule.
    #[default]
    None,
    /// egui draws a frame of the viewport that made the call.
    #[cfg(feature = "egui")]
    Egui(egui::Context),
    /// A function of the app's: a host on raw winit, a test counting wakes.
    Fn(Arc<dyn Fn() + Send + Sync>),
}

impl Wake {
    /// Wakes egui: an answer asks for a frame of the viewport current when the call was made.
    #[cfg(feature = "egui")]
    pub fn egui(ctx: &egui::Context) -> Self {
        Self::Egui(ctx.clone())
    }

    /// Wakes by calling `wake`.
    pub fn from_fn(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::Fn(Arc::new(wake))
    }

    /// The target of one call, taken when it is made: for egui, the viewport current then.
    pub(crate) fn target(&self) -> Target {
        match self {
            Self::None => Target::None,
            #[cfg(feature = "egui")]
            Self::Egui(ctx) => Target::Egui {
                ctx: ctx.clone(),
                viewport: ctx.viewport_id(),
            },
            Self::Fn(wake) => Target::Fn(Arc::clone(wake)),
        }
    }
}

impl fmt::Debug for Wake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("Wake::None"),
            #[cfg(feature = "egui")]
            Self::Egui(_) => f.write_str("Wake::Egui"),
            Self::Fn(_) => f.write_str("Wake::Fn"),
        }
    }
}

/// Whom one call wakes.
#[derive(Clone)]
pub(crate) enum Target {
    None,
    #[cfg(feature = "egui")]
    Egui {
        ctx: egui::Context,
        viewport: egui::ViewportId,
    },
    Fn(Arc<dyn Fn() + Send + Sync>),
}

impl Target {
    /// Asks for a frame.
    pub(crate) fn wake(&self) {
        match self {
            Self::None => {}
            #[cfg(feature = "egui")]
            Self::Egui { ctx, viewport } => ctx.request_repaint_of(*viewport),
            Self::Fn(wake) => wake(),
        }
    }
}
