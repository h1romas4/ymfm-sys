use std::cell::RefCell;
use std::pin::Pin;
use std::rc::Rc;
use ymfm_sys::{InterfaceCallbacks, InterfaceHandler, ffi};

#[derive(Clone)]
struct TestState {
    irq: Rc<RefCell<bool>>,
    busy: Rc<RefCell<bool>>,
    data: Rc<RefCell<[Vec<u8>; 4]>>,
    current_clock: Rc<RefCell<i64>>,
    busy_until: Rc<RefCell<i64>>,
    timers: Rc<RefCell<[i64; 2]>>,
}

fn handler() -> (InterfaceHandler, TestState) {
    let state = TestState {
        irq: Rc::new(RefCell::new(false)),
        busy: Rc::new(RefCell::new(false)),
        data: Rc::new(RefCell::new(std::array::from_fn(|_| Vec::new()))),
        current_clock: Rc::new(RefCell::new(0)),
        busy_until: Rc::new(RefCell::new(0)),
        timers: Rc::new(RefCell::new([-1; 2])),
    };
    let update_irq_state = state.clone();
    let advance_state = state.clone();
    let busy_end_state = state.clone();
    let timer_state = state.clone();
    let external_read_state = state.clone();
    let read_data_state = state.clone();
    let external_write_state = state.clone();
    let write_data_state = state.clone();
    let handler = InterfaceHandler {
        advance_clock: Some(Box::new(move |clocks| {
            let mut current = advance_state.current_clock.borrow_mut();
            *current += clocks;
            *advance_state.busy.borrow_mut() = *current < *advance_state.busy_until.borrow();
            let mut timers = advance_state.timers.borrow_mut();
            let mut expired = 0;
            for (index, deadline) in timers.iter_mut().enumerate() {
                if *deadline >= 0 && *current >= *deadline {
                    *deadline = -1;
                    expired |= 1 << index;
                }
            }
            expired
        })),
        read_data: Some(Box::new(move |access, base, length| {
            read_bytes(&read_data_state, access, base, length)
        })),
        write_data: Some(Box::new(move |access, base, values| {
            for (index, value) in values.iter().copied().enumerate() {
                write_byte(&write_data_state, access, base + index as u32, value);
            }
        })),
        ymfm_external_read: Some(Box::new(move |access, offset| {
            read_byte(&external_read_state, access, offset)
        })),
        ymfm_external_write: Some(Box::new(move |access, offset, value| {
            write_byte(&external_write_state, access, offset, value);
        })),
        ymfm_is_busy: Some(Box::new({
            let state = state.clone();
            move || *state.busy.borrow()
        })),
        ymfm_set_busy_end: Some(Box::new(move |clocks| {
            let current = *busy_end_state.current_clock.borrow();
            *busy_end_state.busy_until.borrow_mut() = current + i64::from(clocks);
            *busy_end_state.busy.borrow_mut() = true;
        })),
        ymfm_set_timer: Some(Box::new(move |tnum, duration| {
            if let Some(deadline) = timer_state.timers.borrow_mut().get_mut(tnum as usize) {
                let current = *timer_state.current_clock.borrow();
                *deadline = if duration < 0 {
                    -1
                } else {
                    current + i64::from(duration)
                };
            }
        })),
        ymfm_update_irq: Some(Box::new(move |asserted| {
            *update_irq_state.irq.borrow_mut() = asserted;
        })),
    };
    (handler, state)
}

fn data_index(access: ffi::AccessClass) -> usize {
    match access {
        ffi::AccessClass::Io => 0,
        ffi::AccessClass::AdpcmA => 1,
        ffi::AccessClass::AdpcmB => 2,
        ffi::AccessClass::Pcm => 3,
        _ => 0,
    }
}

fn read_byte(state: &TestState, access: ffi::AccessClass, offset: u32) -> u8 {
    state.data.borrow()[data_index(access)]
        .get(offset as usize)
        .copied()
        .unwrap_or(0)
}

fn read_bytes(state: &TestState, access: ffi::AccessClass, base: u32, length: u32) -> Vec<u8> {
    (0..length)
        .map(|index| read_byte(state, access, base + index))
        .collect()
}

fn write_byte(state: &TestState, access: ffi::AccessClass, offset: u32, value: u8) {
    let buffer = &mut state.data.borrow_mut()[data_index(access)];
    let index = offset as usize;
    if buffer.len() <= index {
        buffer.resize(index + 1, 0);
    }
    buffer[index] = value;
}

fn write_reg(mut chip: Pin<&mut ffi::Chip>, reg: u8, data: u8) {
    chip.as_mut().write(0, reg);
    chip.as_mut().write(1, data);
}

fn write_port(mut chip: Pin<&mut ffi::Chip>, offset: u32, data: u8) {
    chip.as_mut().write(offset, data);
}

fn write_adpcm_reg(mut chip: Pin<&mut ffi::Chip>, port: u32, base: u8, reg: u8, data: u8) {
    chip.as_mut().write(port, base + reg);
    chip.as_mut().write(port + 1, data);
}

#[test]
fn adpcm_b_memory_selection_reaches_read_and_write_callbacks() {
    for (chip_type, port, base) in [(ffi::ChipType::Ym2608, 2, 0), (ffi::ChipType::Y8950, 0, 7)] {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let writes = Rc::new(RefCell::new(Vec::new()));
        let read_log = reads.clone();
        let write_log = writes.clone();
        let callbacks = InterfaceCallbacks::new(InterfaceHandler::default())
            .with_adpcm_b_read(move |memory, address| {
                let rom = memory == ffi::AdpcmBMemory::Rom;
                read_log.borrow_mut().push((rom, address));
                if rom { 0xa5 } else { 0x5a }
            })
            .with_adpcm_b_write(move |memory, address, data| {
                write_log
                    .borrow_mut()
                    .push((memory == ffi::AdpcmBMemory::Rom, address, data));
            });
        let mut chip = ffi::create_chip_with_callbacks(chip_type, 8_000_000, Box::new(callbacks));

        assert!(chip.adpcm_b_memory() == ffi::AdpcmBMemory::Ram);
        for (bit, memory, expected) in [
            (0, ffi::AdpcmBMemory::Ram, 0x5a),
            (1, ffi::AdpcmBMemory::Rom, 0xa5),
        ] {
            write_adpcm_reg(chip.pin_mut(), port, base, 1, bit);
            assert!(chip.adpcm_b_memory() == memory);
            write_adpcm_reg(chip.pin_mut(), port, base, 0, 0x60);
            write_adpcm_reg(chip.pin_mut(), port, base, 8, 0x42 + bit);
            assert_eq!(writes.borrow().last(), Some(&(bit == 1, 0, 0x42 + bit)));

            write_adpcm_reg(chip.pin_mut(), port, base, 0, 0x20);
            chip.pin_mut().write(port, base + 8);
            let values: Vec<_> = (0..3).map(|_| chip.pin_mut().read(port + 1)).collect();
            assert!(values.contains(&expected));
            assert_eq!(reads.borrow().last().map(|entry| entry.0), Some(bit == 1));
        }
        let saved = chip.pin_mut().save_state();
        write_adpcm_reg(chip.pin_mut(), port, base, 1, 0);
        chip.pin_mut().restore_state(&saved);
        assert!(chip.adpcm_b_memory() == ffi::AdpcmBMemory::Rom);
        chip.pin_mut().reset();
        assert!(chip.adpcm_b_memory() == ffi::AdpcmBMemory::Ram);
    }

    let chip = ffi::create_chip(ffi::ChipType::Ym2610, 8_000_000);
    assert!(chip.adpcm_b_memory() == ffi::AdpcmBMemory::Unsupported);
}

#[test]
fn y8950_address_mapping_tracks_memory_mode_and_restored_state() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let observed = reads.clone();
    let callbacks = InterfaceCallbacks::new(InterfaceHandler::default()).with_adpcm_b_read(
        move |_, address| {
            observed.borrow_mut().push(address);
            0
        },
    );
    let mut chip =
        ffi::create_chip_with_callbacks(ffi::ChipType::Y8950, 3_579_545, Box::new(callbacks));

    write_reg(chip.pin_mut(), 0x09, 0x10);
    write_reg(chip.pin_mut(), 0x0b, 0x12);
    write_reg(chip.pin_mut(), 0x08, 0x02);
    let saved = chip.pin_mut().save_state();

    for (mode, expected) in [(0x00, 0x40), (0x02, 0x20), (0x01, 0x200), (0x03, 0x200)] {
        write_reg(chip.pin_mut(), 0x08, mode);
        write_reg(chip.pin_mut(), 0x07, 0x20);
        chip.pin_mut().write(0, 0x0f);
        chip.pin_mut().read(1);
        assert_eq!(reads.borrow_mut().pop(), Some(expected));
    }

    write_reg(chip.pin_mut(), 0x09, 0x20);
    chip.pin_mut().restore_state(&saved);
    write_reg(chip.pin_mut(), 0x08, 0x00);
    write_reg(chip.pin_mut(), 0x07, 0x20);
    chip.pin_mut().write(0, 0x0f);
    chip.pin_mut().read(1);
    assert_eq!(reads.borrow_mut().pop(), Some(0x40));
}

#[test]
fn adpcm_b_falls_back_to_existing_external_callbacks() {
    let (handler, state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Y8950,
        3_579_545,
        Box::new(InterfaceCallbacks::new(handler)),
    );
    write_reg(chip.pin_mut(), 0x07, 0x60);
    write_reg(chip.pin_mut(), 0x0f, 0x5a);
    assert_eq!(read_byte(&state, ffi::AccessClass::AdpcmB, 0), 0x5a);
    write_reg(chip.pin_mut(), 0x07, 0x20);
    chip.pin_mut().write(0, 0x0f);
    let values: Vec<_> = (0..3).map(|_| chip.pin_mut().read(1)).collect();
    assert!(values.contains(&0x5a));
}

#[test]
fn adpcm_b_read_and_write_handlers_fall_back_independently() {
    let (read_handler, state) = handler();
    let callbacks = InterfaceCallbacks::new(read_handler).with_adpcm_b_read(|_, _| 0xa5);
    let mut chip =
        ffi::create_chip_with_callbacks(ffi::ChipType::Y8950, 3_579_545, Box::new(callbacks));
    write_reg(chip.pin_mut(), 0x07, 0x60);
    write_reg(chip.pin_mut(), 0x0f, 0x5a);
    assert_eq!(read_byte(&state, ffi::AccessClass::AdpcmB, 0), 0x5a);
    write_reg(chip.pin_mut(), 0x07, 0x20);
    chip.pin_mut().write(0, 0x0f);
    assert!((0..3).any(|_| chip.pin_mut().read(1) == 0xa5));

    let (handler, state) = handler();
    write_byte(&state, ffi::AccessClass::AdpcmB, 0, 0x5a);
    let written = Rc::new(RefCell::new(Vec::new()));
    let captured = written.clone();
    let callbacks = InterfaceCallbacks::new(handler)
        .with_adpcm_b_write(move |_, address, data| captured.borrow_mut().push((address, data)));
    let mut chip =
        ffi::create_chip_with_callbacks(ffi::ChipType::Y8950, 3_579_545, Box::new(callbacks));
    write_reg(chip.pin_mut(), 0x07, 0x60);
    write_reg(chip.pin_mut(), 0x0f, 0xa5);
    assert_eq!(&*written.borrow(), &[(0, 0xa5)]);
    write_reg(chip.pin_mut(), 0x07, 0x20);
    chip.pin_mut().write(0, 0x0f);
    assert!((0..3).any(|_| chip.pin_mut().read(1) == 0x5a));
}

#[test]
fn ym2610_adpcm_b_keeps_using_existing_external_handler() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let observed = reads.clone();
    let handler = InterfaceHandler {
        ymfm_external_read: Some(Box::new(move |access, address| {
            if access == ffi::AccessClass::AdpcmB {
                observed.borrow_mut().push(address);
            }
            0
        })),
        ..InterfaceHandler::default()
    };
    let selected_reads = Rc::new(RefCell::new(0));
    let selected = selected_reads.clone();
    let callbacks = InterfaceCallbacks::new(handler).with_adpcm_b_read(move |_, _| {
        *selected.borrow_mut() += 1;
        0
    });
    let mut chip =
        ffi::create_chip_with_callbacks(ffi::ChipType::Ym2610, 8_000_000, Box::new(callbacks));
    write_reg(chip.pin_mut(), 0x10, 0x00);
    write_reg(chip.pin_mut(), 0x18, 0x00);
    assert_eq!(&*reads.borrow(), &[0]);
    assert_eq!(*selected_reads.borrow(), 0);
}

#[test]
fn timer_a_expiry_asserts_irq() {
    let (handler, callback_state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Ym2612,
        7_670_000,
        Box::new(InterfaceCallbacks::new(handler)),
    );
    let channels = chip.channels() as usize;
    assert!(!*callback_state.irq.borrow());

    write_reg(chip.pin_mut(), 0x24, 0xff);
    write_reg(chip.pin_mut(), 0x25, 0x03);
    write_reg(chip.pin_mut(), 0x27, 0x05);

    let mut buffer = vec![0i32; channels];
    let fired = (0..1000).any(|_| {
        chip.pin_mut().generate(&mut buffer);
        *callback_state.irq.borrow()
    });
    assert!(fired, "timer A should have expired and asserted IRQ");

    let status = chip.pin_mut().read(0);
    assert!(
        status & 0x01 != 0,
        "status register should report TIMERA (bit 0)"
    );
}

#[test]
fn irq_callback_is_forwarded_to_rust() {
    let (handler, callback_state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Ym2612,
        7_670_000,
        Box::new(InterfaceCallbacks::new(handler)),
    );
    let channels = chip.channels() as usize;

    write_reg(chip.pin_mut(), 0x24, 0xff);
    write_reg(chip.pin_mut(), 0x25, 0x03);
    write_reg(chip.pin_mut(), 0x27, 0x05);

    let mut buffer = vec![0i32; channels];
    let fired = (0..1000).any(|_| {
        chip.pin_mut().generate(&mut buffer);
        *callback_state.irq.borrow()
    });
    assert!(
        fired,
        "ymfm IRQ notification should reach the Rust callback"
    );
}

#[test]
fn busy_callback_is_owned_by_rust() {
    let (handler, callback_state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Ym2612,
        7_670_000,
        Box::new(InterfaceCallbacks::new(handler)),
    );

    write_reg(chip.pin_mut(), 0x22, 0x00);
    assert!(*callback_state.busy.borrow());

    let mut buffer = vec![0i32; chip.channels() as usize];
    let cleared = (0..1000).any(|_| {
        chip.pin_mut().generate(&mut buffer);
        !*callback_state.busy.borrow()
    });
    assert!(
        cleared,
        "Rust-owned BUSY state should expire as samples advance"
    );
    assert!(!*callback_state.busy.borrow());
}

#[test]
fn opm_delayed_mode_writes_are_host_scheduled() {
    for chip_type in [ffi::ChipType::Ym2151, ffi::ChipType::Ym2164] {
        let (handler, state) = handler();
        let pending = Rc::new(RefCell::new(Vec::new()));
        let scheduled = pending.clone();
        let callbacks =
            InterfaceCallbacks::new(handler).with_delayed_mode_write(move |data, clocks| {
                scheduled.borrow_mut().push((data, clocks));
            });
        let mut chip = ffi::create_chip_with_callbacks(chip_type, 3_579_545, Box::new(callbacks));

        write_reg(chip.pin_mut(), 0x10, 0xff);
        write_reg(chip.pin_mut(), 0x11, 0x03);
        write_reg(chip.pin_mut(), 0x14, 0x05);
        assert_eq!(&*pending.borrow(), &[(0x05, 8)]);
        assert_eq!(state.timers.borrow()[0], -1);

        let saved = chip.pin_mut().save_state();
        let saved_pending = pending.borrow().clone();
        let saved_clock = *state.current_clock.borrow();
        let saved_timers = *state.timers.borrow();
        *state.current_clock.borrow_mut() += 7;
        assert_eq!(state.timers.borrow()[0], -1);
        *state.current_clock.borrow_mut() += 1;
        let (data, _) = pending.borrow_mut().remove(0);
        assert!(chip.pin_mut().apply_delayed_mode_write(data));
        assert!(state.timers.borrow()[0] >= 0);

        let mut samples = vec![0; chip.channels() as usize];
        assert!((0..100).any(|_| {
            chip.pin_mut().generate(&mut samples);
            *state.irq.borrow()
        }));

        write_reg(chip.pin_mut(), 0x14, 0x15);
        assert_eq!(&*pending.borrow(), &[(0x15, 8)]);
        assert!(*state.irq.borrow());
        *state.current_clock.borrow_mut() += 7;
        assert!(*state.irq.borrow());
        *state.current_clock.borrow_mut() += 1;
        let (data, _) = pending.borrow_mut().remove(0);
        assert!(chip.pin_mut().apply_delayed_mode_write(data));
        assert!(!*state.irq.borrow());

        chip.pin_mut().restore_state(&saved);
        *pending.borrow_mut() = saved_pending;
        *state.current_clock.borrow_mut() = saved_clock;
        *state.timers.borrow_mut() = saved_timers;
        assert_eq!(&*pending.borrow(), &[(0x05, 8)]);
        let (data, _) = pending.borrow_mut().remove(0);
        assert!(chip.pin_mut().apply_delayed_mode_write(data));
        assert!(state.timers.borrow()[0] >= 0);
    }
}

#[test]
fn mode_writes_are_immediate_without_scheduler() {
    let (handler, state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Ym2151,
        3_579_545,
        Box::new(InterfaceCallbacks::new(handler)),
    );
    write_reg(chip.pin_mut(), 0x10, 0xff);
    write_reg(chip.pin_mut(), 0x11, 0x03);
    write_reg(chip.pin_mut(), 0x14, 0x05);
    assert!(state.timers.borrow()[0] >= 0);

    let mut non_opm = ffi::create_chip(ffi::ChipType::Ym2149, 2_000_000);
    assert!(!non_opm.pin_mut().apply_delayed_mode_write(0x05));
}

#[test]
fn opm_pending_writes_preserve_host_order_and_reset_is_immediate() {
    let (handler, state) = handler();
    let pending = Rc::new(RefCell::new(Vec::new()));
    let scheduled = pending.clone();
    let callbacks =
        InterfaceCallbacks::new(handler).with_delayed_mode_write(move |value, clocks| {
            scheduled.borrow_mut().push((value, clocks));
        });
    let mut chip =
        ffi::create_chip_with_callbacks(ffi::ChipType::Ym2151, 3_579_545, Box::new(callbacks));

    write_reg(chip.pin_mut(), 0x10, 0xff);
    write_reg(chip.pin_mut(), 0x11, 0x03);
    write_reg(chip.pin_mut(), 0x14, 0x05);
    write_reg(chip.pin_mut(), 0x14, 0x00);
    assert_eq!(&*pending.borrow(), &[(0x05, 8), (0x00, 8)]);
    let (start, _) = pending.borrow_mut().remove(0);
    assert!(chip.pin_mut().apply_delayed_mode_write(start));
    assert!(state.timers.borrow()[0] >= 0);
    let (stop, _) = pending.borrow_mut().remove(0);
    assert!(chip.pin_mut().apply_delayed_mode_write(stop));
    assert_eq!(state.timers.borrow()[0], -1);

    write_reg(chip.pin_mut(), 0x14, 0x05);
    chip.pin_mut().reset();
    assert_eq!(&*pending.borrow(), &[(0x05, 8)]);
    pending.borrow_mut().clear();
    assert_eq!(state.timers.borrow()[0], -1);
}

#[test]
fn ymf278b_extended_and_pcm_ports_follow_upstream_mapping() {
    let (handler, _callback_state) = handler();
    let mut chip = ffi::create_chip_with_callbacks(
        ffi::ChipType::Ymf278B,
        33_868_800,
        Box::new(InterfaceCallbacks::new(handler)),
    );

    // YMF278B enables its PCM port through register 0x105 (NEW2).
    write_port(chip.pin_mut(), 2, 0x05);
    write_port(chip.pin_mut(), 3, 0x02);

    // Select PCM memory access mode and address 0x0010 through offsets 4/5.
    write_port(chip.pin_mut(), 4, 0x02);
    write_port(chip.pin_mut(), 5, 0x01);
    write_port(chip.pin_mut(), 4, 0x03);
    write_port(chip.pin_mut(), 5, 0x00);
    write_port(chip.pin_mut(), 4, 0x04);
    write_port(chip.pin_mut(), 5, 0x00);
    write_port(chip.pin_mut(), 4, 0x05);
    write_port(chip.pin_mut(), 5, 0x10);

    // Offset 4 selects the PCM data register and offset 5 writes the byte.
    write_port(chip.pin_mut(), 4, 0x06);
    write_port(chip.pin_mut(), 5, 0xa5);

    // The PCM data port is readable and advances the external address.
    write_port(chip.pin_mut(), 4, 0x05);
    write_port(chip.pin_mut(), 5, 0x10);
    write_port(chip.pin_mut(), 4, 0x06);
    assert_eq!(chip.pin_mut().read(5), 0xa5);
}
