/** @typedef {import("../../ghost").Ghost} Ghost */

// The words of the Norwegian Meteorological Institute, which covers the whole world and asks for no key.
const SKY = [["thunder", "temporali"], ["snow", "neve"], ["sleet", "neve mista a pioggia"], ["showers", "rovesci"], ["rain", "pioggia"], ["fog", "nebbia"], ["partlycloudy", "poco nuvoloso"], ["cloudy", "nuvoloso"], ["fair", "quasi sereno"], ["clearsky", "sereno"]];
const sky = symbol => SKY.find(([word]) => symbol.includes(word))?.[1] ?? "variabile";

/** @param {Ghost} ghost */
async function get(ghost, url, query) {
  const r = await ghost.fetch(url, { query });
  if (!r.ok) throw new Error(`Il servizio meteo ha risposto ${r.status}`);
  return r.json();
}

/** @param {Ghost} ghost */
async function forecast(ghost, city, days) {
  // A city does not move: it is looked up once.
  const key = "place:" + city.toLowerCase();
  let place = await ghost.store.get(key);
  if (!place) {
    const found = (await get(ghost, "https://geocoding-api.open-meteo.com/v1/search", { name: city, count: 1, language: "it" })).results?.[0];
    if (!found) throw new Error(`Non trovo la città «${city}»`);
    place = { name: found.name, lat: Number(found.latitude.toFixed(3)), lon: Number(found.longitude.toFixed(3)) };
    await ghost.store.set(key, place);
  }
  const { properties: { timeseries } } = await get(ghost, "https://api.met.no/weatherapi/locationforecast/2.0/compact", { lat: place.lat, lon: place.lon });
  // Hours come in UTC: "now" ends with the owner's offset, as in +01:00.
  const [, sign, h, m] = ghost.now.match(/([+-])(\d\d):(\d\d)$/) ?? [, "+", "00", "00"], offset = (sign === "-" ? -1 : 1) * (h * 60 + +m) * 60000;
  const byDay = new Map();
  for (const { time, data } of timeseries) {
    const local = new Date(Date.parse(time) + offset).toISOString(), day = local.slice(0, 10), next = data.next_1_hours ?? data.next_6_hours;
    if (!byDay.has(day)) byDay.set(day, { degrees: [], rain: 0, noon: 24, symbol: "" });
    const d = byDay.get(day), far = Math.abs(Number(local.slice(11, 13)) - 13);
    d.degrees.push(data.instant.details.air_temperature);
    d.rain += next?.details.precipitation_amount ?? 0;
    if (next && far < d.noon) { d.noon = far; d.symbol = next.summary.symbol_code; }
  }
  return {
    city: place.name,
    days: [...byDay].slice(0, days).map(([day, d]) => ({
      day, sky: sky(d.symbol), min: Math.round(Math.min(...d.degrees)), max: Math.round(Math.max(...d.degrees)), rain_mm: Math.round(d.rain * 10) / 10,
    })),
  };
}

/** @type {import("../../ghost").Plugin} */
export default {
  actions: {
    forecast: (input, ghost) => forecast(ghost, input.city || ghost.settings.city, Math.min(Math.max(input.days || 3, 1), 7)),
  },
  async schedule(ghost) {
    const when = ghost.settings.morning;
    if (when === "Mai") return;
    const { city, days: [today] } = await forecast(ghost, ghost.settings.city, 1);
    if (when === "Solo se piove" && today.rain_mm < 1) return;
    await ghost.tell(`oggi a ${city} ${today.sky}, da ${today.min} a ${today.max} gradi${today.rain_mm ? `, pioggia ${today.rain_mm} mm` : ""}.`);
  },
};
