"""Translate synthetic discharge text to plain Spanish with one local model, and check the values.

Usage: run.py <name> <model.gguf>
Each segment runs twice: "raw" gives the model the text as it is, and "locked" replaces doses,
dates, and drug names with placeholders first, then puts the source values back by code.
"""
import json, re, subprocess, sys, time, urllib.request

name, model = sys.argv[1:3]
PORT = 8911
MT = name.startswith("hy-mt")

# From tests/fixtures/discharge-summary.txt, with the wrapped sentence joined.
FIXTURE = """Reason for your stay
Community-acquired pneumonia. History of atrial fibrillation (AF) and restless legs syndrome.
At discharge: BP 128/76 mmHg, HR 72 bpm, SpO2 96% on room air.
NEW: Amoxicillin 500 mg capsule. Take 1 capsule PO TID for 7 days.
CHANGED: Metoprolol tartrate 25 mg tablet. Take 1/2 tablet (12.5 mg) PO BID.
CONTINUE: Apixaban 5 mg tablet. Take 1 tablet PO BID.
Do not stop taking apixaban unless your doctor tells you to. Stopping it suddenly can raise your risk of a stroke.
CONTINUE: Digoxin 0.125 mg tablet. Take 1 tablet by mouth once daily.
CONTINUE: Ropinirole 0.5 mg tablet. Take 1 tablet PO QHS.
AS NEEDED: Acetaminophen 500 mg tablet. Take 1 tablet every 6 hours as needed for pain.
Do not take more than 3,000 mg of acetaminophen in 24 hours.
STOP: Ibuprofen 200 mg. It can cause bleeding when taken with apixaban.
Dr. Alex Sample, primary care: 03/16/2026 at 10:30 AM. Phone: 555-0142.
Repeat chest X-ray in 6 weeks.
Blood test for potassium in 2 weeks. No fasting is needed.
Do not lift more than 10 lb for 1 week.
Do not drive for 48 hours.
Walk for 10 to 15 minutes, twice a day, as you are able.
A temperature of 100.4°F (38.0°C) or higher.
A cough that is not better after 3 days.
Black stools, or bleeding that does not stop after 10 minutes.
Chest pain, severe trouble breathing, or sudden weakness on one side.""".split("\n")

# Invented sentences that are easy to get wrong.
HARD = """Hold warfarin for 2 days before the procedure, then resume.
NPO after midnight.
Take on an empty stomach, at least 30 minutes before breakfast.
Do not skip doses even if you feel better.
Avoid NSAIDs unless your cardiologist approves.
Your echo was unremarkable.
Your culture came back positive.
Weigh yourself every morning. Call if you gain more than 3 lb in 1 day or 5 lb in 1 week.
Keep the dressing dry. You may shower after 48 hours, but do not soak in a tub.
You may resume your regular diet as tolerated.""".split("\n")

DRUGS = "Amoxicillin|Metoprolol tartrate|Apixaban|Digoxin|Ropinirole|Acetaminophen|Ibuprofen|warfarin"
GLOSSARY = {
    "PO": "por la boca", "TID": "tres veces al día", "BID": "dos veces al día",
    "QHS": "a la hora de dormir", "NPO": "no comer ni beber nada", "once daily": "una vez al día",
}
UNITS = r"mg|mmHg|bpm|lb|%|°F|°C"
VALUE = re.compile(
    rf"\b(?:{DRUGS})\b|\b(?:PO (?:TID|BID|QHS)|NPO|PO|TID|BID|QHS|once daily)\b"
    rf"|\d{{3}}-\d{{4}}|\d+/\d+/\d+|\d+:\d+ [AP]M|(?<![A-Za-z\d])\d[\d,./]*\d?\s?(?:(?:{UNITS})(?!\w))?", re.I)


def lock(text):
    values = []
    def put(match):
        value = match.group()
        tail = " " if value.endswith(" ") else ""
        values.append(value.strip())
        return f"{{{len(values)}}}" + tail
    return VALUE.sub(put, text), values


def restore(text, values):
    def explain(value):
        words = [value] if value in GLOSSARY else value.split()
        notes = [GLOSSARY[w] for w in words if w in GLOSSARY]
        return f"{value} ({', '.join(notes)})" if notes else value
    return re.sub(r"\{(\d+)\}", lambda m: explain(values[int(m[1]) - 1]), text)


def numbers(text):
    return sorted(n.rstrip(".,") for n in re.findall(r"\d[\d,./:]*", text))


def problems_raw(source, output):
    a, b = numbers(source), numbers(output)
    return [] if a == b else [f"numbers {a} became {b}"]


def problems_locked(source_locked, values, output):
    found = sorted(int(n) for n in re.findall(r"\{(\d+)\}", output))
    wanted = list(range(1, len(values) + 1))
    bad = [] if found == wanted else [f"placeholders {wanted} became {found}"]
    extra = re.findall(r"\d+", re.sub(r"\{\d+\}", "", output))
    return bad + ([f"new numbers {extra}"] if extra else [])


def negation(source, output):
    if re.search(r"\b(not|no|avoid|don't|npo|stop:)\b", source, re.I):
        if not re.search(r"\b(no|ni|sin|nunca|evite|evitar|suspend\w+|deje|dejar|ningun\w*)\b", output, re.I):
            return ["negation may be lost"]
    return []


SYSTEM = (
    "You translate hospital papers for a patient who reads Spanish. "
    "Write plain Latin American Spanish that someone with little schooling understands, and use 'usted'. "
    "Replace medical jargon with everyday words. Keep the full meaning, including every warning and every 'not'. "
    "Do not add advice, facts, or comments. Do not leave anything out. "
    "Copy numbers and anything in braces, such as {1}, exactly. Output only the Spanish text."
)


def ask(text, locked):
    if MT:
        keep = (" You must retain every placeholder such as {1} exactly once. Do not omit or translate it." if locked else "")
        messages = [{"role": "user", "content": "Translate the following text into Spanish. Note that you should "
                     f"only output the translated result without any additional explanation.{keep}\n\n{text}"}]
    else:
        messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": text}]
    body = {"messages": messages, "temperature": 0, "seed": 1, "max_tokens": 400,
            "chat_template_kwargs": {"enable_thinking": False}}
    request = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions",
                                     json.dumps(body).encode(), {"Content-Type": "application/json"})
    reply = json.load(urllib.request.urlopen(request, timeout=120))
    choice = reply["choices"][0]
    if choice["finish_reason"] != "stop":
        print("  finish_reason", choice["finish_reason"])
    return choice["message"]["content"].strip()


log = open(f"{name}.server.log", "w")
server = subprocess.Popen(["llama-server", "-m", model, "--port", str(PORT), "--host", "127.0.0.1",
                           "-c", "4096", "-ngl", "99", "-np", "1", "--jinja"], stdout=log, stderr=log)
try:
    start = time.time()
    while True:
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health"); break
        except Exception:
            if server.poll() is not None: sys.exit(f"server stopped, see {name}.server.log")
            if time.time() - start > 60: sys.exit("server did not start")
            time.sleep(0.3)
    rows, start = [], time.time()
    for group, segments in (("fixture", FIXTURE), ("hard", HARD)):
        for source in segments:
            raw = ask(source, False)
            masked, values = lock(source)
            answer = ask(masked, True)
            bad = problems_locked(masked, values, answer) + negation(source, restore(answer, values) if not
                  problems_locked(masked, values, answer) else answer)
            rows.append({"group": group, "source": source, "raw": raw,
                         "raw_problems": problems_raw(source, raw) + negation(source, raw),
                         "masked": masked, "masked_output": answer, "locked_problems": bad,
                         "locked": restore(answer, values) if not bad else None})
    seconds = time.time() - start
    rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(server.pid)])) / 1e6
finally:
    server.terminate(); server.wait()

json.dump({"name": name, "seconds": seconds, "rss_gb": rss, "rows": rows},
          open(f"{name}.json", "w"), ensure_ascii=False, indent=1)
raw_bad = sum(bool(r["raw_problems"]) for r in rows)
lock_bad = sum(bool(r["locked_problems"]) for r in rows)
print(f"{name}: {len(rows)} segments x2 in {seconds:.0f} s, {rss:.1f} GB resident, "
      f"flagged raw {raw_bad}, flagged locked {lock_bad}")
