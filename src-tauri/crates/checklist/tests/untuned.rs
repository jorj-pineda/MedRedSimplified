//! Sentences and layouts that were written after the rules, to measure them.
//!
//! Each round was run once against rules that had not seen it. The rules were then improved, so
//! only the first-run counts below say how the rules do on new text. Round 4 is the best estimate.
//! After round 4, only three rules changed. Two could lose the urgency of a warning, and one could
//! drop "you do not need to take" a medicine.
//!
//! | Round | Texts with items | Texts without items |
//! |---|---|---|
//! | 1 | 27 of 35 | 9 of 10 |
//! | 2 | 26 of 35 | 10 of 10 |
//! | 3 | 22 of 35 | 10 of 10 |
//! | 4 | 24 of 40 | 9 of 10 |
//!
//! A text counts only if every item has the right category and the exact text.

use checklist::Category::{self, *};
use checklist::Urgency::{Call, CallNow, Emergency, NotStated};
use checklist::find;

/// A document and its expected items.
type Case = (&'static str, &'static [(Category, &'static str)]);

fn check(cases: &[Case]) {
    for (document, expected) in cases {
        let items = find(&document.lines().collect::<Vec<_>>()).items;
        let found: Vec<_> = items
            .iter()
            .map(|i| (i.category, i.text.as_str()))
            .collect();
        assert_eq!(found, *expected, "in: {document}");
    }
}

#[test]
fn round_1() {
    check(&[
        (
            "Gabapentin 300 mg: one capsule at night for nerve pain.",
            &[(
                Medication,
                "Gabapentin 300 mg: one capsule at night for nerve pain.",
            )],
        ),
        (
            "Use your albuterol inhaler, 2 puffs every 4 hours if you are wheezing.",
            &[(
                Medication,
                "Use your albuterol inhaler, 2 puffs every 4 hours if you are wheezing.",
            )],
        ),
        (
            "Your dose of losartan was lowered to 25 mg once a day.",
            &[(
                Medication,
                "Your dose of losartan was lowered to 25 mg once a day.",
            )],
        ),
        (
            "Inject 10 units of insulin glargine under the skin at bedtime.",
            &[(
                Medication,
                "Inject 10 units of insulin glargine under the skin at bedtime.",
            )],
        ),
        (
            "Swallow the pill whole with a full glass of water.",
            &[(
                Medication,
                "Swallow the pill whole with a full glass of water.",
            )],
        ),
        (
            "We stopped your amlodipine because your blood pressure was low.",
            &[(
                StopMedication,
                "We stopped your amlodipine because your blood pressure was low.",
            )],
        ),
        (
            "Please hold your metformin for 48 hours after the scan.",
            &[(
                StopMedication,
                "Please hold your metformin for 48 hours after the scan.",
            )],
        ),
        (
            "Quit taking the sleeping pills.",
            &[(StopMedication, "Quit taking the sleeping pills.")],
        ),
        (
            "Never double up on a missed dose.",
            &[(Precaution, "Never double up on a missed dose.")],
        ),
        (
            "Eat small, frequent meals and stay away from greasy food.",
            &[(
                Precaution,
                "Eat small, frequent meals and stay away from greasy food.",
            )],
        ),
        (
            "Change the dressing every other day.",
            &[(Precaution, "Change the dressing every other day.")],
        ),
        (
            "Weigh yourself each morning and write the number down.",
            &[(
                Precaution,
                "Weigh yourself each morning and write the number down.",
            )],
        ),
        (
            "It is important that you do not get the cast wet.",
            &[(
                Precaution,
                "It is important that you do not get the cast wet.",
            )],
        ),
        (
            "Limit salt to 2,000 mg per day.",
            &[(Precaution, "Limit salt to 2,000 mg per day.")],
        ),
        (
            "You can go back to school next Monday.",
            &[(Restriction, "You can go back to school next Monday.")],
        ),
        (
            "Nothing heavier than a gallon of milk for 4 weeks.",
            &[(
                Restriction,
                "Nothing heavier than a gallon of milk for 4 weeks.",
            )],
        ),
        (
            "An appointment has been made for you with Dr. Sample on April 2 at 9:15 AM.",
            &[(
                Appointment,
                "An appointment has been made for you with Dr. Sample on April 2 at 9:15 AM.",
            )],
        ),
        (
            "Have your INR checked on Friday.",
            &[(Appointment, "Have your INR checked on Friday.")],
        ),
        (
            "Physical therapy will call you to set up a first session.",
            &[(
                Appointment,
                "Physical therapy will call you to set up a first session.",
            )],
        ),
        (
            "We recommend a colonoscopy within 3 months.",
            &[(Appointment, "We recommend a colonoscopy within 3 months.")],
        ),
        (
            "Come back to the wound clinic on 04/09/2026.",
            &[(Appointment, "Come back to the wound clinic on 04/09/2026.")],
        ),
        (
            "Let us know if the swelling gets worse.",
            &[(WarningSign(Call), "Let us know if the swelling gets worse.")],
        ),
        (
            "Phone the surgeon's office at once for a fever above 101.5°F.",
            &[(
                WarningSign(CallNow),
                "Phone the surgeon's office at once for a fever above 101.5°F.",
            )],
        ),
        (
            "Dial 911 for slurred speech or a drooping face.",
            &[(
                WarningSign(Emergency),
                "Dial 911 for slurred speech or a drooping face.",
            )],
        ),
        (
            "Severe headache or confusion needs emergency care.",
            &[(
                WarningSign(Emergency),
                "Severe headache or confusion needs emergency care.",
            )],
        ),
        (
            "Return to the ED if the vomiting does not stop.",
            &[(
                WarningSign(Emergency),
                "Return to the ED if the vomiting does not stop.",
            )],
        ),
        (
            "If the wound opens, contact your surgeon immediately.",
            &[(
                WarningSign(CallNow),
                "If the wound opens, contact your surgeon immediately.",
            )],
        ),
        (
            "SYMPTOMS TO REPORT\n* Weight gain of 3 lb in one day\n* Swollen ankles",
            &[
                (WarningSign(NotStated), "Weight gain of 3 lb in one day"),
                (WarningSign(NotStated), "Swollen ankles"),
            ],
        ),
        (
            "DIET:\nLow sodium\nACTIVITY:\nAs tolerated",
            &[(Precaution, "Low sodium"), (Restriction, "As tolerated")],
        ),
        (
            "Seek help right away if you have:\n- Trouble speaking\n- One-sided weakness",
            &[
                (WarningSign(Emergency), "Trouble speaking"),
                (WarningSign(Emergency), "One-sided weakness"),
            ],
        ),
        (
            "Stop taking these:\n1) Aleve\n2) Advil",
            &[(StopMedication, "Aleve"), (StopMedication, "Advil")],
        ),
        (
            "Your Medicines\nWarfarin 5 mg, 1 tablet every evening\nDo not take with cranberry juice",
            &[
                (Medication, "Warfarin 5 mg, 1 tablet every evening"),
                (Precaution, "Do not take with cranberry juice"),
            ],
        ),
        (
            "Appointments\nHeart clinic, Friday 03/20/2026, 8:00 AM\nLab work, 03/27/2026",
            &[
                (Appointment, "Heart clinic, Friday 03/20/2026, 8:00 AM"),
                (Appointment, "Lab work, 03/27/2026"),
            ],
        ),
        ("Your blood pressure stayed normal during your stay.", &[]),
        ("The CT scan of your head did not show any bleeding.", &[]),
        (
            "Mr. Doe lives at home with his wife and does not smoke.",
            &[],
        ),
        ("Discharge condition: stable", &[]),
        ("Surgery: appendectomy on 03/05/2026", &[]),
        ("Dr. Alex Sample was your attending physician.", &[]),
        ("The patient tolerated a regular diet.", &[]),
        ("Vital signs\nTemp 98.6°F\nPulse 80", &[]),
        ("Pneumonia is an infection of the lungs.", &[]),
        ("Pending results: blood culture", &[]),
    ]);
}

#[test]
fn round_2() {
    check(&[
        (
            "Levothyroxine 50 mcg by mouth each morning on an empty stomach",
            &[(
                Medication,
                "Levothyroxine 50 mcg by mouth each morning on an empty stomach",
            )],
        ),
        (
            "Put one drop in each eye three times a day for 5 days.",
            &[(
                Medication,
                "Put one drop in each eye three times a day for 5 days.",
            )],
        ),
        (
            "Your new blood pressure pill is carvedilol 6.25 mg twice daily.",
            &[(
                Medication,
                "Your new blood pressure pill is carvedilol 6.25 mg twice daily.",
            )],
        ),
        (
            "For pain, you may take acetaminophen 650 mg every 6 hours.",
            &[(
                Medication,
                "For pain, you may take acetaminophen 650 mg every 6 hours.",
            )],
        ),
        (
            "Do NOT restart your blood thinner until the surgeon says it is safe.",
            &[(
                Precaution,
                "Do NOT restart your blood thinner until the surgeon says it is safe.",
            )],
        ),
        (
            "Hydrochlorothiazide: DISCONTINUED",
            &[(StopMedication, "Hydrochlorothiazide: DISCONTINUED")],
        ),
        (
            "You should stop glipizide.",
            &[(StopMedication, "You should stop glipizide.")],
        ),
        (
            "Skip the evening dose of insulin if you are not eating.",
            &[(
                Precaution,
                "Skip the evening dose of insulin if you are not eating.",
            )],
        ),
        (
            "Raise your leg on two pillows when you sit.",
            &[(Precaution, "Raise your leg on two pillows when you sit.")],
        ),
        (
            "You must not eat or drink after midnight.",
            &[(Precaution, "You must not eat or drink after midnight.")],
        ),
        (
            "Smoking slows healing, so please do not smoke.",
            &[(Precaution, "Smoking slows healing, so please do not smoke.")],
        ),
        (
            "Wear the sling day and night for 2 weeks.",
            &[(Precaution, "Wear the sling day and night for 2 weeks.")],
        ),
        (
            "Showers are okay after 24 hours, but no tub baths.",
            &[(
                Restriction,
                "Showers are okay after 24 hours, but no tub baths.",
            )],
        ),
        (
            "Rest for the next 2 days.",
            &[(Restriction, "Rest for the next 2 days.")],
        ),
        (
            "Avoid contact sports until cleared by your doctor.",
            &[(
                Restriction,
                "Avoid contact sports until cleared by your doctor.",
            )],
        ),
        (
            "Off work until 03/20/2026.",
            &[(Restriction, "Off work until 03/20/2026.")],
        ),
        (
            "Your next visit with the lung doctor is on May 6.",
            &[(
                Appointment,
                "Your next visit with the lung doctor is on May 6.",
            )],
        ),
        (
            "Please get labs drawn one week before you see us.",
            &[(
                Appointment,
                "Please get labs drawn one week before you see us.",
            )],
        ),
        (
            "An MRI of the knee is planned for next month.",
            &[(Appointment, "An MRI of the knee is planned for next month.")],
        ),
        (
            "The clinic will contact you to arrange a hearing test.",
            &[(
                Appointment,
                "The clinic will contact you to arrange a hearing test.",
            )],
        ),
        (
            "Contact your care team if you gain more than 5 lb in a week.",
            &[(
                WarningSign(Call),
                "Contact your care team if you gain more than 5 lb in a week.",
            )],
        ),
        (
            "Tell your nurse right away about any new numbness.",
            &[(
                WarningSign(CallNow),
                "Tell your nurse right away about any new numbness.",
            )],
        ),
        (
            "Get to an emergency room if you cough up blood.",
            &[(
                WarningSign(Emergency),
                "Get to an emergency room if you cough up blood.",
            )],
        ),
        (
            "Trouble swallowing or a swollen tongue: call 911.",
            &[(
                WarningSign(Emergency),
                "Trouble swallowing or a swollen tongue: call 911.",
            )],
        ),
        (
            "Have someone take you to the hospital if you become confused.",
            &[(
                WarningSign(Emergency),
                "Have someone take you to the hospital if you become confused.",
            )],
        ),
        (
            "Any sudden vision loss is an emergency.",
            &[(
                WarningSign(Emergency),
                "Any sudden vision loss is an emergency.",
            )],
        ),
        (
            "CALL THE CLINIC IF\nPain gets worse\nYou have a fever\nGO TO THE EMERGENCY ROOM IF\nYou pass out",
            &[
                (WarningSign(Call), "Pain gets worse"),
                (WarningSign(Call), "You have a fever"),
                (WarningSign(Emergency), "You pass out"),
            ],
        ),
        (
            "What to do at home\n- Ice the knee for 20 minutes\n- Keep your leg up\nWhen to call us\n- The knee is hot or red",
            &[
                (Precaution, "Ice the knee for 20 minutes"),
                (Precaution, "Keep your leg up"),
                (WarningSign(Call), "The knee is hot or red"),
            ],
        ),
        (
            "Medications to stop\n- Lisinopril 10 mg daily\nMedications to continue\n- Metformin 500 mg twice a day",
            &[
                (StopMedication, "Lisinopril 10 mg daily"),
                (Medication, "Metformin 500 mg twice a day"),
            ],
        ),
        (
            "Activity restrictions: no driving for 1 week, no lifting over 20 lb\nDiet: soft foods only",
            &[
                (
                    Restriction,
                    "Activity restrictions: no driving for 1 week, no lifting over 20 lb",
                ),
                (Precaution, "Diet: soft foods only"),
            ],
        ),
        (
            "1. Take your antibiotic with food\nand finish the whole bottle.\n2. Do not drink alcohol.\n3. See your doctor in 1 week.",
            &[
                (
                    Medication,
                    "Take your antibiotic with food and finish the whole bottle.",
                ),
                (Precaution, "Do not drink alcohol."),
                (Appointment, "See your doctor in 1 week."),
            ],
        ),
        (
            "Danger signs\nCall 911 for any of these:\n• Not breathing well\n• Blue lips",
            &[
                (WarningSign(Emergency), "Not breathing well"),
                (WarningSign(Emergency), "Blue lips"),
            ],
        ),
        (
            "You must wear the boot\nwhenever you walk.",
            &[(Restriction, "You must wear the boot whenever you walk.")],
        ),
        (
            "Medication list\nTiotropium inhaler, 1 capsule inhaled daily\nPrednisone 20 mg daily for 3 days, then stop",
            &[
                (Medication, "Tiotropium inhaler, 1 capsule inhaled daily"),
                (Medication, "Prednisone 20 mg daily for 3 days, then stop"),
            ],
        ),
        ("Your heart rate was fast when you arrived.", &[]),
        ("Asthma makes the airways narrow and causes wheezing.", &[]),
        (
            "You had an ultrasound on 03/05/2026, which was normal.",
            &[],
        ),
        ("The patient denies chest pain, fever, or chills.", &[]),
        (
            "In the emergency room, you received IV fluids and morphine 4 mg.",
            &[],
        ),
        ("Your wife called 911 when you fainted.", &[]),
        ("Insurance: Example Health Plan", &[]),
        ("Weight 82 kg, height 178 cm", &[]),
        ("Your stay: 03/04/2026 to 03/07/2026", &[]),
        (
            "PROCEDURES\nCardiac catheterization 03/05/2026\nEchocardiogram 03/06/2026",
            &[],
        ),
    ]);
}

#[test]
fn round_3() {
    check(&[
        (
            "Metoprolol succinate ER 50 mg PO daily",
            &[(Medication, "Metoprolol succinate ER 50 mg PO daily")],
        ),
        (
            "Your doctor increased your furosemide to 40 mg twice a day.",
            &[(
                Medication,
                "Your doctor increased your furosemide to 40 mg twice a day.",
            )],
        ),
        (
            "Resume clopidogrel tomorrow.",
            &[(Medication, "Resume clopidogrel tomorrow.")],
        ),
        (
            "Pantoprazole should be taken 30 minutes before breakfast.",
            &[(
                Medication,
                "Pantoprazole should be taken 30 minutes before breakfast.",
            )],
        ),
        (
            "Do not take sildenafil with nitroglycerin.",
            &[(Precaution, "Do not take sildenafil with nitroglycerin.")],
        ),
        (
            "Stop the aspirin 7 days before your surgery.",
            &[(
                StopMedication,
                "Stop the aspirin 7 days before your surgery.",
            )],
        ),
        (
            "We want you to stop taking lisinopril.",
            &[(StopMedication, "We want you to stop taking lisinopril.")],
        ),
        (
            "Meloxicam is on hold until you see the kidney doctor.",
            &[(
                StopMedication,
                "Meloxicam is on hold until you see the kidney doctor.",
            )],
        ),
        (
            "Grapefruit juice is not allowed with this medicine.",
            &[(
                Precaution,
                "Grapefruit juice is not allowed with this medicine.",
            )],
        ),
        (
            "Check your blood sugar before meals and at bedtime.",
            &[(
                Precaution,
                "Check your blood sugar before meals and at bedtime.",
            )],
        ),
        (
            "Cough and deep breathe 10 times every hour.",
            &[(Precaution, "Cough and deep breathe 10 times every hour.")],
        ),
        (
            "Try not to scratch the rash.",
            &[(Precaution, "Try not to scratch the rash.")],
        ),
        (
            "Under no circumstances should you remove the drain.",
            &[(
                Precaution,
                "Under no circumstances should you remove the drain.",
            )],
        ),
        (
            "Climb stairs one at a time with help.",
            &[(Restriction, "Climb stairs one at a time with help.")],
        ),
        (
            "Sexual activity is safe after 2 weeks.",
            &[(Restriction, "Sexual activity is safe after 2 weeks.")],
        ),
        (
            "You are not to put weight on your left foot.",
            &[(Restriction, "You are not to put weight on your left foot.")],
        ),
        (
            "Dr. Sample would like to see you in 10 days.",
            &[(Appointment, "Dr. Sample would like to see you in 10 days.")],
        ),
        (
            "Ask your family doctor for a referral to a kidney specialist.",
            &[(
                Appointment,
                "Ask your family doctor for a referral to a kidney specialist.",
            )],
        ),
        (
            "You are due for a mammogram in June.",
            &[(Appointment, "You are due for a mammogram in June.")],
        ),
        (
            "Ring the ward if the stitches come apart.",
            &[(
                WarningSign(Call),
                "Ring the ward if the stitches come apart.",
            )],
        ),
        (
            "Any fever over 100.4°F means you should call us the same day.",
            &[(
                WarningSign(CallNow),
                "Any fever over 100.4°F means you should call us the same day.",
            )],
        ),
        (
            "Your doctor should know about any black stools.",
            &[(
                WarningSign(Call),
                "Your doctor should know about any black stools.",
            )],
        ),
        (
            "Get medical help immediately if your lips turn blue.",
            &[(
                WarningSign(Emergency),
                "Get medical help immediately if your lips turn blue.",
            )],
        ),
        (
            "Do not wait if you have chest pain. Call 911.",
            &[(
                WarningSign(Emergency),
                "Do not wait if you have chest pain. Call 911.",
            )],
        ),
        (
            "Seek emergency care for:\nshortness of breath\nseizure\nCall Dr. Sample for:\nconstipation",
            &[
                (WarningSign(Emergency), "shortness of breath"),
                (WarningSign(Emergency), "seizure"),
                (WarningSign(Call), "constipation"),
            ],
        ),
        (
            "REASONS TO CALL 911\n> Severe chest pressure\n> Fainting",
            &[
                (WarningSign(Emergency), "Severe chest pressure"),
                (WarningSign(Emergency), "Fainting"),
            ],
        ),
        (
            "Take These Medicines\nVitamin D 1,000 units daily\nDo Not Take These Medicines\nAleve\nAdvil",
            &[
                (Medication, "Vitamin D 1,000 units daily"),
                (StopMedication, "Aleve"),
                (StopMedication, "Advil"),
            ],
        ),
        (
            "Instructions for you\na. No driving for 24 hours\nb. Drink plenty of fluids",
            &[
                (Restriction, "No driving for 24 hours"),
                (Precaution, "Drink plenty of fluids"),
            ],
        ),
        (
            "Your appointments\nDate: 03/16/2026\nTime: 10:30 AM\nWith: Dr. Sample\nDate: 03/20/2026\nTime: 9:00 AM\nWith: Heart clinic",
            &[
                (
                    Appointment,
                    "Date: 03/16/2026 Time: 10:30 AM With: Dr. Sample",
                ),
                (
                    Appointment,
                    "Date: 03/20/2026 Time: 9:00 AM With: Heart clinic",
                ),
            ],
        ),
        (
            "Wound care\nWash with mild soap and pat dry.\nNo lotion on the cut.",
            &[
                (Precaution, "Wash with mild soap and pat dry."),
                (Precaution, "No lotion on the cut."),
            ],
        ),
        (
            "Follow-up appointments:\n• Dr. Alex Sample (surgery), in 2 weeks\n• Dr. Jordan Example (heart), in 1 month",
            &[
                (Appointment, "Dr. Alex Sample (surgery), in 2 weeks"),
                (Appointment, "Dr. Jordan Example (heart), in 1 month"),
            ],
        ),
        (
            "Call your doctor if you have\nPain that does not go away with medicine\nTake warfarin 5 mg every evening.",
            &[
                (
                    WarningSign(Call),
                    "Pain that does not go away with medicine",
                ),
                (Medication, "Take warfarin 5 mg every evening."),
            ],
        ),
        ("You had a stroke in 2019 and take no medicines.", &[]),
        ("The wound was cleaned and closed with 6 stitches.", &[]),
        ("Warfarin prevents blood clots.", &[]),
        ("Your potassium was 3.4 on 03/06/2026.", &[]),
        ("Lisinopril was given daily during the stay.", &[]),
        ("Patients with asthma often have a cough at night.", &[]),
        ("Discharged to: home with family", &[]),
        ("Medication Dose Frequency Last taken", &[]),
        (
            "PATIENT EDUCATION\nHeart failure means the heart does not pump well.",
            &[],
        ),
        (
            "Signed electronically by Alex Sample, MD on 03/07/2026 at 11:20 AM",
            &[],
        ),
    ]);
}

#[test]
fn round_4() {
    check(&[
        (
            "Take one tablet of furosemide when you wake up.",
            &[(
                Medication,
                "Take one tablet of furosemide when you wake up.",
            )],
        ),
        (
            "Your eye drops go in the left eye four times a day.",
            &[(
                Medication,
                "Your eye drops go in the left eye four times a day.",
            )],
        ),
        (
            "We added spironolactone 25 mg once daily.",
            &[(Medication, "We added spironolactone 25 mg once daily.")],
        ),
        (
            "Celecoxib was stopped because of your kidneys.",
            &[(
                StopMedication,
                "Celecoxib was stopped because of your kidneys.",
            )],
        ),
        (
            "Pause your weekly methotrexate until the infection clears.",
            &[(
                StopMedication,
                "Pause your weekly methotrexate until the infection clears.",
            )],
        ),
        (
            "Please don't take any aspirin before the procedure.",
            &[(
                Precaution,
                "Please don't take any aspirin before the procedure.",
            )],
        ),
        (
            "Never share your pain pills with anyone.",
            &[(Precaution, "Never share your pain pills with anyone.")],
        ),
        (
            "Ice the ankle for 15 minutes, 4 times a day.",
            &[(Precaution, "Ice the ankle for 15 minutes, 4 times a day.")],
        ),
        (
            "Leave the steri-strips on until they fall off.",
            &[(Precaution, "Leave the steri-strips on until they fall off.")],
        ),
        (
            "Sleep with your head raised.",
            &[(Precaution, "Sleep with your head raised.")],
        ),
        (
            "Take short walks several times a day.",
            &[(Restriction, "Take short walks several times a day.")],
        ),
        (
            "Please make a visit with Dr. Example for next week.",
            &[(
                Appointment,
                "Please make a visit with Dr. Example for next week.",
            )],
        ),
        (
            "Repeat labs: CBC and BMP in 1 week.",
            &[(Appointment, "Repeat labs: CBC and BMP in 1 week.")],
        ),
        (
            "Call us if your pain is not controlled.",
            &[(WarningSign(Call), "Call us if your pain is not controlled.")],
        ),
        (
            "Vomiting for more than a day? Call the office.",
            &[(
                WarningSign(Call),
                "Vomiting for more than a day? Call the office.",
            )],
        ),
        (
            "Let the doctor know right away if you see blood in your urine.",
            &[(
                WarningSign(CallNow),
                "Let the doctor know right away if you see blood in your urine.",
            )],
        ),
        (
            "If you feel like hurting yourself, call 988 or 911.",
            &[(
                WarningSign(Emergency),
                "If you feel like hurting yourself, call 988 or 911.",
            )],
        ),
        (
            "Go straight to the ER for a seizure.",
            &[(
                WarningSign(Emergency),
                "Go straight to the ER for a seizure.",
            )],
        ),
        (
            "You need urgent care if your throat starts to close.",
            &[(
                WarningSign(Emergency),
                "You need urgent care if your throat starts to close.",
            )],
        ),
        (
            "GET EMERGENCY HELP IF YOU HAVE:\n• Face drooping\n• Arm weakness\nCONTACT YOUR DOCTOR IF YOU HAVE:\n• Loose stools for 2 days\n• A cough that brings up yellow\nmucus",
            &[
                (WarningSign(Emergency), "Face drooping"),
                (WarningSign(Emergency), "Arm weakness"),
                (WarningSign(Call), "Loose stools for 2 days"),
                (WarningSign(Call), "A cough that brings up yellow mucus"),
            ],
        ),
        (
            "Discharge Medications\n1. Eliquis 5 mg twice a day\n2. STOP Plavix\n3. Lipitor 40 mg at night",
            &[
                (Medication, "Eliquis 5 mg twice a day"),
                (StopMedication, "STOP Plavix"),
                (Medication, "Lipitor 40 mg at night"),
            ],
        ),
        (
            "Medicines you should not take\n- Motrin\n- Aleve",
            &[(StopMedication, "Motrin"), (StopMedication, "Aleve")],
        ),
        (
            "Do not do any of the following for 6 weeks:\n- Drive\n- Lift your child",
            &[(Precaution, "Drive"), (Precaution, "Lift your child")],
        ),
        (
            "Call your doctor if you have a fever,\nchills, or a wound that\nsmells bad. Keep the wound dry.",
            &[
                (
                    WarningSign(Call),
                    "Call your doctor if you have a fever, chills, or a wound that smells bad.",
                ),
                (Precaution, "Keep the wound dry."),
            ],
        ),
        (
            "Exercise\nStart with 5 minutes of walking\nAdd 1 minute each day",
            &[
                (Restriction, "Start with 5 minutes of walking"),
                (Restriction, "Add 1 minute each day"),
            ],
        ),
        (
            "Important: do not stop prednisone suddenly.",
            &[(Precaution, "Important: do not stop prednisone suddenly.")],
        ),
        ("Your fever went away on the second day.", &[]),
        ("Family history: father had a stroke", &[]),
        ("The nurse checked your blood sugar every 4 hours.", &[]),
        ("Metformin helps control blood sugar.", &[]),
        ("You walked 50 feet with physical therapy.", &[]),
        ("Attending physician: Dr. Alex Sample", &[]),
        ("O2 sat 97%, RR 16, afebrile", &[]),
        ("Procedure: knee replacement, 03/04/2026", &[]),
        ("High blood pressure can lead to heart disease.", &[]),
    ]);
}

/// Texts that the rules still get wrong, with what they give now. The best answer is in the comment.
/// When a rule starts to handle one, move it to a test above.
#[test]
fn known_misses() {
    check(&[
        // Restriction
        (
            "Use crutches until your next visit.",
            &[(Appointment, "Use crutches until your next visit.")],
        ),
        // Restriction
        ("Stairs are fine, but take them slowly.", &[]),
        // StopMedication
        (
            "Throw away any leftover tramadol; you no longer need it.",
            &[(
                Precaution,
                "Throw away any leftover tramadol; you no longer need it.",
            )],
        ),
        // Medication
        (
            "Rinse your mouth after each use of the fluticasone inhaler.",
            &[(
                Precaution,
                "Rinse your mouth after each use of the fluticasone inhaler.",
            )],
        ),
        // Medication
        (
            "If the pain is bad, take one oxycodone tablet, but no more than 4 in a day.",
            &[(
                Precaution,
                "If the pain is bad, take one oxycodone tablet, but no more than 4 in a day.",
            )],
        ),
        // Appointment
        (
            "Remember your eye exam on April 14 at 1:30 PM.",
            &[(Precaution, "Remember your eye exam on April 14 at 1:30 PM.")],
        ),
        // Medication
        (
            "Dissolve one packet in water and drink it each morning.",
            &[],
        ),
        // Medication
        ("Sertraline 50 mg - 1 tab PO qAM", &[]),
        // Medication
        ("Pick up your prescriptions at the pharmacy today.", &[]),
        // StopMedication
        (
            "No more ibuprofen or naproxen.",
            &[(Precaution, "No more ibuprofen or naproxen.")],
        ),
        // Precaution
        ("A soft diet is best for the first week.", &[]),
        // Restriction
        ("Lifting is limited to 5 lb.", &[]),
        // Restriction
        ("You are cleared to drive in one week.", &[]),
        // Restriction
        (
            "Kneeling and squatting are not allowed for 6 weeks.",
            &[(
                Precaution,
                "Kneeling and squatting are not allowed for 6 weeks.",
            )],
        ),
        // Restriction
        (
            "Keep weight off your right leg.",
            &[(Precaution, "Keep weight off your right leg.")],
        ),
        // Appointment
        ("Plan to see a skin doctor within the month.", &[]),
        // Appointment
        (
            "Your bandage check is on Tuesday at 3 PM with the nurse.",
            &[],
        ),
        // Appointment
        ("A home nurse will visit on March 9.", &[]),
        // WarningSign(NotStated)
        (
            "Be alert for bruising or nosebleeds.",
            &[(WarningSign(Call), "Be alert for bruising or nosebleeds.")],
        ),
        // the second item is Restriction, and "Next appointment" is only a heading
        (
            "Things to avoid\n- Alcohol\n- Hot tubs\nNext appointment\nDr. Sample, 04/02/2026",
            &[
                (Precaution, "Alcohol"),
                (Precaution, "Hot tubs"),
                (Appointment, "Next appointment"),
                (Appointment, "Dr. Sample, 04/02/2026"),
            ],
        ),
        // no items
        (
            "An echocardiogram on 03/05/2026 found no problems.",
            &[(
                Appointment,
                "An echocardiogram on 03/05/2026 found no problems.",
            )],
        ),
    ]);
}
