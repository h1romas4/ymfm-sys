use std::cell::RefCell;

use crate::ffi;

pub type ReadDataHandler = Box<dyn Fn(ffi::AccessClass, u32, u32) -> Vec<u8>>;
pub type WriteDataHandler = Box<dyn FnMut(ffi::AccessClass, u32, &[u8])>;
pub type ExternalWriteHandler = Box<dyn FnMut(ffi::AccessClass, u32, u8)>;
type DelayedModeWriteHandler = Box<dyn FnMut(u8, u32)>;
type AdpcmBReadHandler = Box<dyn FnMut(ffi::AdpcmBMemory, u32) -> u8>;
type AdpcmBWriteHandler = Box<dyn FnMut(ffi::AdpcmBMemory, u32, u8)>;

/// User-provided ymfm interface handlers. Each callback is optional; omitted
/// callbacks use the corresponding no-op/default behavior.
#[derive(Default)]
pub struct InterfaceHandler {
    pub advance_clock: Option<Box<dyn FnMut(i64) -> u8>>,
    pub read_data: Option<ReadDataHandler>,
    pub write_data: Option<WriteDataHandler>,
    pub ymfm_external_read: Option<Box<dyn FnMut(ffi::AccessClass, u32) -> u8>>,
    pub ymfm_external_write: Option<ExternalWriteHandler>,
    pub ymfm_is_busy: Option<Box<dyn Fn() -> bool>>,
    pub ymfm_set_busy_end: Option<Box<dyn FnMut(u32)>>,
    pub ymfm_set_timer: Option<Box<dyn FnMut(u32, i32)>>,
    pub ymfm_update_irq: Option<Box<dyn FnMut(bool)>>,
}

/// Opaque callback adapter owned by the native chip instance.
pub struct InterfaceCallbacks {
    handler: RefCell<InterfaceHandler>,
    delayed_mode_write: RefCell<Option<DelayedModeWriteHandler>>,
    adpcm_b_read: RefCell<Option<AdpcmBReadHandler>>,
    adpcm_b_write: RefCell<Option<AdpcmBWriteHandler>>,
}

impl InterfaceCallbacks {
    /// Create a callback adapter containing the supplied host handlers.
    pub fn new(handler: InterfaceHandler) -> Self {
        Self {
            handler: RefCell::new(handler),
            delayed_mode_write: RefCell::new(None),
            adpcm_b_read: RefCell::new(None),
            adpcm_b_write: RefCell::new(None),
        }
    }

    /// Register a host scheduler for OPM mode writes.
    ///
    /// The callback receives the register value and delay in master clocks.
    /// It must schedule the value for later application with
    /// [`ffi::Chip::apply_delayed_mode_write`], after the callback has returned.
    /// The host owns the pending writes, including their ordering, cancellation
    /// on reset, and preservation alongside saved chip state.
    pub fn with_delayed_mode_write(self, handler: impl FnMut(u8, u32) + 'static) -> Self {
        *self.delayed_mode_write.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// Handle YM2608/Y8950 ADPCM-B reads with the current ROM/RAM selection.
    /// When omitted, the existing external-read handler is used.
    pub fn with_adpcm_b_read(
        self,
        handler: impl FnMut(ffi::AdpcmBMemory, u32) -> u8 + 'static,
    ) -> Self {
        *self.adpcm_b_read.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// Handle YM2608/Y8950 ADPCM-B writes with the current ROM/RAM selection.
    /// When omitted, the existing external-write handler is used.
    pub fn with_adpcm_b_write(
        self,
        handler: impl FnMut(ffi::AdpcmBMemory, u32, u8) + 'static,
    ) -> Self {
        *self.adpcm_b_write.borrow_mut() = Some(Box::new(handler));
        self
    }
}

/// Create an adapter whose callbacks all use their default behavior.
pub(crate) fn default_callbacks() -> Box<InterfaceCallbacks> {
    Box::new(InterfaceCallbacks::new(InterfaceHandler::default()))
}

/// Schedule an OPM mode write if the host registered a scheduler.
pub(crate) fn ymfm_sync_mode_write_delayed(
    callbacks: &InterfaceCallbacks,
    data: u8,
    clocks: u32,
) -> bool {
    if let Some(handler) = callbacks.delayed_mode_write.borrow_mut().as_mut() {
        handler(data, clocks);
        true
    } else {
        false
    }
}

/// Forward ymfm's IRQ state change to the host callback, if configured.
pub(crate) fn ymfm_update_irq(callbacks: &InterfaceCallbacks, asserted: bool) {
    if let Some(handler) = callbacks.handler.borrow_mut().ymfm_update_irq.as_mut() {
        handler(asserted);
    }
}

/// Advance host-side time and return the timer-expiry bit mask from the callback.
/// Returns `0` when no callback is configured.
pub(crate) fn advance_clock(callbacks: &InterfaceCallbacks, clocks: i64) -> u8 {
    callbacks
        .handler
        .borrow_mut()
        .advance_clock
        .as_mut()
        .map_or(0, |handler| handler(clocks))
}

/// Forward ymfm's BUSY deadline to the host callback, if configured.
pub(crate) fn ymfm_set_busy_end(callbacks: &InterfaceCallbacks, clocks: u32) {
    if let Some(handler) = callbacks.handler.borrow_mut().ymfm_set_busy_end.as_mut() {
        handler(clocks);
    }
}

/// Ask the host whether the emulated device is BUSY.
/// Returns `false` when no callback is configured.
pub(crate) fn ymfm_is_busy(callbacks: &InterfaceCallbacks) -> bool {
    callbacks
        .handler
        .borrow()
        .ymfm_is_busy
        .as_ref()
        .is_some_and(|handler| handler())
}

/// Forward a timer number and duration to the host callback, if configured.
pub(crate) fn ymfm_set_timer(callbacks: &InterfaceCallbacks, tnum: u32, duration_in_clocks: i32) {
    if let Some(handler) = callbacks.handler.borrow_mut().ymfm_set_timer.as_mut() {
        handler(tnum, duration_in_clocks);
    }
}

/// Read one byte from ymfm's external memory or I/O interface.
/// Returns `0` when no callback is configured.
pub(crate) fn ymfm_external_read(
    callbacks: &InterfaceCallbacks,
    access: ffi::AccessClass,
    offset: u32,
    memory: ffi::AdpcmBMemory,
) -> u8 {
    if memory != ffi::AdpcmBMemory::Unsupported
        && let Some(handler) = callbacks.adpcm_b_read.borrow_mut().as_mut()
    {
        return handler(memory, offset);
    }
    callbacks
        .handler
        .borrow_mut()
        .ymfm_external_read
        .as_mut()
        .map_or(0, |handler| handler(access, offset))
}

/// Read a block from host-managed external data.
/// Returns zero-filled data when no callback is configured.
pub(crate) fn read_data(
    callbacks: &InterfaceCallbacks,
    access: ffi::AccessClass,
    base: u32,
    length: u32,
) -> Vec<u8> {
    callbacks.handler.borrow().read_data.as_ref().map_or_else(
        || vec![0; length as usize],
        |handler| handler(access, base, length),
    )
}

/// Forward one byte written through ymfm's external memory or I/O interface.
pub(crate) fn ymfm_external_write(
    callbacks: &InterfaceCallbacks,
    access: ffi::AccessClass,
    offset: u32,
    data: u8,
    memory: ffi::AdpcmBMemory,
) {
    if memory != ffi::AdpcmBMemory::Unsupported
        && let Some(handler) = callbacks.adpcm_b_write.borrow_mut().as_mut()
    {
        handler(memory, offset, data);
        return;
    }
    if let Some(handler) = callbacks.handler.borrow_mut().ymfm_external_write.as_mut() {
        handler(access, offset, data);
    }
}

/// Forward a block write to host-managed external data, if configured.
pub(crate) fn write_data(
    callbacks: &InterfaceCallbacks,
    access: ffi::AccessClass,
    base: u32,
    data: &[u8],
) {
    if let Some(handler) = callbacks.handler.borrow_mut().write_data.as_mut() {
        handler(access, base, data);
    }
}
