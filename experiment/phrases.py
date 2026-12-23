"""Second test: reword risky English phrases by code before the model sees them. Usage: phrases.py <name> <model>"""
import re, sys
src = open("run.py").read()
head, tail = src.split('log = open(')
exec(head)
SENTENCES = """Hold warfarin for 2 days before the procedure, then resume.
Hold metformin the morning of surgery.
Hold your lisinopril if you are vomiting.
Hold this medicine if your heart rate is below 60.
Hold pressure on the site for 10 minutes.
NPO after midnight.
Avoid NSAIDs unless your cardiologist approves.
Your echo was unremarkable.
Your culture came back positive.
Chest pain, severe trouble breathing, or sudden weakness on one side.
Call 911 if you have chest pain.
Discontinue aspirin.
Your biopsy was negative.
Follow up with your PCP in 2 weeks.""".split("\n")
MEDS = "warfarin|metformin|lisinopril|aspirin|apixaban"
RULES = [
    (rf"\bHold ((?:your )?(?:{MEDS})|this medicine)\b", r"Do not take \1"),
    (r"\bDiscontinue\b", "Stop taking"),
    (r"\bNPO\b", "Do not eat or drink anything"),
    (r"\bNSAIDs\b", "medicines such as ibuprofen and naproxen (NSAIDs)"),
    (r"\bunremarkable\b", "without unusual findings"),
    (r"\becho\b", "echocardiogram (heart ultrasound)"),
    (r"\bculture\b", "lab culture test"),
    (r"\bPCP\b", "primary care doctor"),
]
DRUGS += "|metformin|lisinopril|aspirin"
VALUE = re.compile(VALUE.pattern.replace("warfarin)", "warfarin|metformin|lisinopril|aspirin)", 1), re.I)
def reword(t):
    for a, b in RULES: t = re.sub(a, b, t)
    return t
body = 'log = open(' + tail
body = body[:body.index("    rows, start")] + '''
    for s in SENTENCES:
        print("EN      ", s)
        for label, t in (("locked  ", s), ("+phrases", reword(s))):
            m, v = lock(t); out = ask(m, True); bad = problems_locked(m, v, out)
            print(" ", label, restore(out, v) if not bad else f"{out} !! {bad}")
finally:
    server.terminate(); server.wait()
'''
exec(body)
