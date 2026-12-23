//! Whether ClipCraft starts when the user signs in to Windows.

/// What Windows will do at the next sign-in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StartupState {
    /// It cannot be read or changed on this system.
    #[default]
    Unavailable,
    Off,
    /// This copy of ClipCraft starts.
    On,
    /// ClipCraft is on the list, but the user turned it off in Task Manager or
    /// in Windows' settings. Only the user can turn it on again there.
    TurnedOffInWindows,
    /// The list names a program at another path: ClipCraft was moved, or
    /// another copy of it was turned on.
    OtherPath(String),
    /// The list names this copy, whose program was moved or deleted since it
    /// started, so Windows will find nothing to start.
    Missing(String),
}
