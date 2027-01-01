const lista = document.querySelector("ul");
const caja = document.querySelector("#nota");
const aviso = document.querySelector("#aviso");

async function pinta() {
  const notas = await (await fetch("/notas")).json();
  lista.replaceChildren(...notas.map((t) => Object.assign(document.createElement("li"), { textContent: t })));
}

document.querySelector("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const r = await fetch("/notas", { method: "POST", body: caja.value });
  aviso.textContent = r.ok ? "" : await r.text();
  if (r.ok) caja.value = "";
  await pinta();
  caja.focus();
});

pinta();
