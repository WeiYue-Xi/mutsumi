//! Horizontal pairs along each silhouette, in the sheet's original pixels.
//! Only triangles inside the outline are drawn. No white colour key is applied
//! to the eye, collar or ribbon. The same index lists survive the entire trip.
use bongocat_render::{DrawableSnapshot, Vertex};

type Row = [u16; 3]; // height, left edge, right edge

#[rustfmt::skip]
pub(super) const BODY: &[Row] = &[
    [23,814,855],[26,794,874],[30,777,889],[40,752,912],[50,735,928],
    [60,722,940],[70,712,949],[80,703,957],[90,696,964],[100,690,970],
    [120,680,979],[140,672,985],[160,666,989],[180,662,992],[210,659,992],
    [230,661,991],[250,666,990],[256,669,990],[256,700,990],[280,701,989],
    [290,697,989],[297,691,989],[302,687,989],[307,686,989],[320,688,990],
    [330,692,991],[340,699,993],[350,708,995],[355,716,996],[358,722,996],
    [360,730,997],[361,759,997],[380,760,1002],[390,759,1005],[400,750,1008],
    [420,738,1013],[425,731,1014],[430,726,1015],[440,724,1016],[450,719,1017],
    [460,713,1017],[470,710,1016],[480,708,1014],[497,709,1010],[497,725,1010],
    [510,724,1005],[520,727,1006],[530,728,1005],[550,722,1002],[560,719,999],
    [560,719,879],[574,715,876],[585,712,871],[595,709,865],
    [610,706,869],[630,701,875],[650,697,880],[655,697,878],
    [660,702,870],[665,712,855],[669,727,840],[671,749,816],
];

#[rustfmt::skip]
pub(super) const ARM: &[Row] = &[
    [387,804,821],[390,798,829],[395,793,833],[400,789,836],[410,784,839],
    [425,781,841],[450,779,840],[485,776,835],[520,774,830],[548,773,826],
    [564,774,826],[567,776,824],[568,778,821],[586,775,823],[612,776,822],
    [620,778,820],[626,783,817],[630,789,812],[635,795,810],[638,798,805],
];

#[rustfmt::skip]
pub(super) const LEG: &[Row] = &[
    [610,755,829],[673,755,829],[700,759,828],[715,761,830],[725,762,832],
    [735,764,834],[750,765,836],[770,767,837],[800,769,835],[840,771,831],
    [845,765,831],[850,761,831],[853,755,834],[860,739,836],[865,724,838],
    [870,716,839],[875,713,840],[880,711,840],[900,710,840],[905,711,840],
    [909,717,837],[911,724,807],[912,732,773],
];

pub(super) fn strip(part: &mut DrawableSnapshot, rows: &[Row]) {
    for (row, &[y, left, right]) in rows.iter().enumerate() {
        let next = part.vertices.len() as u16;
        for x in [left, right] {
            let (x, y) = (f32::from(x), f32::from(y));
            part.vertices.push(Vertex {
                position: [x, y],
                uv: [x / 1672.0, 1.0 - y / 941.0],
            });
        }
        if row > 0 {
            part.indices
                .extend([next - 2, next - 1, next, next, next - 1, next + 1]);
        }
    }
}

// Extend adjacent cloth under the moving sleeve and hand, preserving the
// waist seam and the pleats. These triangles move with the uniform.
#[rustfmt::skip]
pub(super) fn details(part: &mut DrawableSnapshot) {
    // Separate tapered locks leave transparent space between the tips.
    strip(part, &[[560,879,902],[580,877,900],[595,875,892],[605,872,880],[610,870,872]]);
    strip(part, &[[560,902,930],[580,901,927],[596,898,916],[608,894,903],[612,893,895]]);
    strip(part, &[[560,930,960],[580,928,953],[596,924,943],[605,921,932],[610,919,922]]);
    strip(part, &[[560,960,999],[575,961,992],[590,960,975],[600,956,965],[606,952,957]]);

    let start = part.vertices.len();
    strip(part, &[
        [405,782,785],[420,777,779],[440,765,772],[470,760,771],
        [510,756,769],[531,754,769],
    ]);
    for (row, [x1, x2]) in part.vertices[start..].chunks_exact_mut(2).zip([
        [783.,836.],[778.,841.],[768.,843.],[766.,842.],[765.,836.],
        [765.,835.],
    ]) {
        row[0].position[0] = x1;
        row[1].position[0] = x2;
    }
    // Two adjacent pleats line up with the original folds below the fingers.
    for (top, bottom) in [(775.,777.), (800.,811.)] {
        let start = part.vertices.len();
        strip(part, &[[531,740,769],[585,734,768],[644,729,761]]);
        for (i, row) in part.vertices[start..].chunks_exact_mut(2).enumerate() {
            let center = top + (bottom - top) * (i as f32 * 0.5);
            let half = 17.0 + i as f32;
            row[0].position[0] = center - half;
            row[1].position[0] = center + half + if top == 800.0 { 12.0 - 5.0 * i as f32 } else { 0.0 };
        }
    }
}
