//! Public API smoke tests for `ull-ssd1681`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::{
    delay::{CheckedDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    spi::{Mock as SpiMock, Transaction as SpiTx},
};
use ull_ssd1681::{
    Color, Config, DeepSleepMode, Error, FRAME_LEN, Framebuffer, Orientation, Ssd1681,
};

#[derive(Default)]
struct Plan {
    spi: Vec<SpiTx<u8>>,
    dc: Vec<PinTx>,
    rst: Vec<PinTx>,
    busy: Vec<PinTx>,
    delay: Vec<DelayTx>,
}

impl Plan {
    fn cmd(&mut self, command: u8, data: &[u8]) {
        self.dc.push(PinTx::set(State::Low));
        self.spi.extend([
            SpiTx::transaction_start(),
            SpiTx::write_vec(vec![command]),
            SpiTx::transaction_end(),
        ]);
        if !data.is_empty() {
            self.dc.push(PinTx::set(State::High));
            self.spi.extend([
                SpiTx::transaction_start(),
                SpiTx::write_vec(data.to_vec()),
                SpiTx::transaction_end(),
            ]);
        }
    }

    fn idle(&mut self) {
        self.busy.push(PinTx::get(State::Low));
    }

    fn init(&mut self) {
        self.rst
            .extend([PinTx::set(State::Low), PinTx::set(State::High)]);
        self.delay
            .extend([DelayTx::delay_ms(10), DelayTx::delay_ms(10)]);
        self.idle();
        self.cmd(0x12, &[]);
        self.delay.push(DelayTx::delay_ms(10));
        self.idle();
        for (command, data) in [
            (0x01, &[0xC7, 0x00, 0x00][..]),
            (0x11, &[0x03]),
            (0x44, &[0x00, 0x18]),
            (0x45, &[0x00, 0x00, 0xC7, 0x00]),
            (0x3C, &[0x05]),
            (0x18, &[0x80]),
        ] {
            self.cmd(command, data);
        }
        for command in [0x47, 0x46] {
            self.cmd(command, &[0xF7]);
            self.idle();
        }
        self.cmd(0x22, &[0xB1]);
        self.cmd(0x20, &[]);
        self.idle();
    }

    fn ram_write(&mut self, command: u8, frame: &[u8]) {
        self.cmd(0x4E, &[0x00]);
        self.cmd(0x4F, &[0x00, 0x00]);
        self.cmd(command, frame);
    }

    fn refresh(&mut self, border: u8, mode: u8) {
        self.cmd(0x3C, &[border]);
        self.cmd(0x22, &[mode]);
        self.cmd(0x20, &[]);
        self.idle();
    }
}

type TestDriver = Ssd1681<SpiMock<u8>, PinMock, PinMock, PinMock, CheckedDelay>;

fn driver(plan: &Plan) -> TestDriver {
    Ssd1681::new(
        SpiMock::new(&plan.spi),
        PinMock::new(&plan.dc),
        PinMock::new(&plan.rst),
        PinMock::new(&plan.busy),
        CheckedDelay::new(&plan.delay),
    )
}

fn finish(epd: TestDriver) {
    let (mut spi, mut dc, mut rst, mut busy, mut delay) = epd.release();
    spi.done();
    dc.done();
    rst.done();
    busy.done();
    delay.done();
}

#[test]
fn framebuffer_draw_flow_and_release() {
    block_on(async {
        let mut storage = [0u8; FRAME_LEN];
        let mut fb = Framebuffer::new(&mut storage).with_orientation(Orientation::Rotate0);
        fb.clear(Color::White);
        fb.set_pixel(0, 0, Color::Black);
        let first_frame = *fb.as_bytes();

        fb.set_pixel(8, 0, Color::Black);
        let second_frame = *fb.as_bytes();

        let mut plan = Plan::default();
        plan.init();
        plan.ram_write(0x24, &first_frame);
        plan.ram_write(0x26, &first_frame);
        plan.refresh(0x05, 0xF7);
        plan.ram_write(0x24, &second_frame);
        plan.refresh(0x80, 0xFF);
        plan.ram_write(0x26, &second_frame);
        plan.cmd(0x10, &[0x01]);

        let mut epd = driver(&plan);
        assert_eq!(epd.config(), Config::default());

        epd.init().await.unwrap();
        epd.display_full(&first_frame).await.unwrap();
        epd.display_partial(fb.as_bytes()).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode1).await.unwrap();

        finish(epd);
    })
}

#[test]
fn raw_command_escape_hatch() {
    block_on(async {
        let mut plan = Plan::default();
        plan.cmd(0x3C, &[0x05]);
        let mut epd = driver(&plan);
        epd.write_command(0x3C, &[0x05]).await.unwrap();
        finish(epd);
    })
}

#[test]
fn stuck_busy_times_out_instead_of_hanging() {
    block_on(async {
        let plan = Plan {
            busy: vec![PinTx::get(State::High); 3],
            delay: vec![DelayTx::delay_ms(1); 2],
            ..Plan::default()
        };
        let mut epd = driver(&plan);
        assert_eq!(epd.wait_until_idle(2).await, Err(Error::BusyTimeout));
        finish(epd);
    })
}
