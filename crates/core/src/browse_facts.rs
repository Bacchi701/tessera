//! El explorador de archivos: el panel de detalles. Se ve a la derecha, con la foto, el nombre y los datos de lo elegido
//! o, sin nada elegido, de la carpeta. Lo que Windows sabe de un archivo lo da [`crate::browse::Art::facts`].

use crate::browse::{Browse, Kit};
use crate::browse_menu::Act;
use crate::browse_view::{Parts, bar, mark};
use crate::brush::Brush;
use crate::roll::Roll;
use crate::ui::RectF;

/// El panel.
#[derive(Default)]
pub(crate) struct Facts {
    pub roll: Roll,
}

pub(crate) fn draw(v: &mut Brush<Act>, b: &mut Browse, p: &Parts, kit: &Kit) {
    let r = p.facts;
    if r.w == 0.0 {
        return;
    }
    bar(v, p.facts_down, mark(&b.facts.roll, &p.facts_down, kit), Act::FactsBar);
    v.line(RectF { w: 1.0, ..r });
    v.area(RectF::new(r.x - 4.0, r.y, 8.0, r.h), Act::FactsEdge);
}
