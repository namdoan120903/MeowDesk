//! The Sound tab: which sounds are heard, and how loud.

use super::{
    canvas::{bold, regular, Area},
    theme::{MUTED, PINK, RULE, WHITE},
    HitTarget, UiPanel, CARD_GAP, CARD_W, COLUMNS, LEFT, WIDTH,
};
use crate::domain::types::{EngineSnapshot, TypingSound, Volume};

const CARD_H: f32 = 60.;

fn texts(sound: TypingSound) -> (&'static str, &'static str) {
    match sound {
        TypingSound::Off => ("Off", "Quiet keys"),
        TypingSound::Thock => ("Thock", "Deep and full"),
        TypingSound::Creamy => ("Creamy", "Round, smooth"),
        TypingSound::Poppy => ("Poppy", "Short, bouncy"),
        TypingSound::Clacky => ("Clacky", "Crisp, bright"),
        TypingSound::Clicky => ("Clicky", "Classic click"),
    }
}

impl UiPanel {
    pub(super) fn render_sound(&mut self, snap: &EngineSnapshot) {
        let settings = &snap.settings;
        self.switch_row(
            93.,
            ("Cat sounds", "They meow when you pet or feed them."),
            settings.hears_cats(),
            HitTarget::CatSounds,
        );

        self.canvas.rect(Area::new(LEFT, 142., WIDTH, 1.), RULE);
        self.canvas
            .text("Typing sounds", (20., 153.), bold(13.5, WHITE));
        let hint = "Real keyboards, from soft to strong. Click to hear.";
        self.canvas.text(hint, (20., 170.), regular(12., MUTED));
        for (i, sound) in TypingSound::ALL.into_iter().enumerate() {
            let card = Area::new(
                LEFT + (i % COLUMNS) as f32 * (CARD_W + CARD_GAP),
                194. + (i / COLUMNS) as f32 * (CARD_H + CARD_GAP),
                CARD_W,
                CARD_H,
            );
            let selected = settings.heard_typing() == sound;
            self.card(card, selected, HitTarget::TypingSound(sound));
            let (name, feel) = texts(sound);
            let (name_ink, y) = (if selected { PINK } else { WHITE }, card.y);
            let line = |y, h| Area { y, h, ..card };
            self.canvas
                .label(name, line(y + 9., 22.), bold(13.5, name_ink));
            self.canvas
                .label(feel, line(y + 31., 18.), regular(12., MUTED));
        }

        self.canvas.rect(Area::new(LEFT, 336., WIDTH, 1.), RULE);
        let row = Area::new(20., 350., 80., 36.);
        self.canvas.text_left("Volume", row, bold(13.5, WHITE));
        let choices = [
            ("Quiet", Volume::Quiet),
            ("Normal", Volume::Normal),
            ("Loud", Volume::Loud),
        ];
        let choices = choices
            .map(|(label, volume)| (label, settings.volume == volume, HitTarget::Volume(volume)));
        self.segments(Area::new(108., 350., 240., 36.), choices.into());
    }
}
