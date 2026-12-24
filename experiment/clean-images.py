# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy==2.2.6", "opencv-python-headless==4.12.0.88"]
# ///
"""Clean every test image the way the app could before OCR: find the page, flatten the light, remove
noise, straighten, and enlarge to about 300 dpi. The steps never look at the expected text.

uv run experiment/clean-images.py <image folder> <output folder>
"""

import json
import shutil
import sys
from multiprocessing import Pool
from pathlib import Path

import cv2
import numpy as np

cv2.setNumThreads(1)
WIDTH, HEIGHT = 2550, 3300  # US Letter at 300 dpi


def four_corners(outline):
    """The outline as four corners, from the top left and clockwise, or None."""
    hull = cv2.convexHull(outline)
    for tolerance in np.arange(0.005, 0.06, 0.005):
        corners = cv2.approxPolyDP(hull, tolerance * cv2.arcLength(hull, True), True)[:, 0]
        if len(corners) == 4:
            total, difference = corners.sum(1), corners[:, 0] - corners[:, 1]
            order = [total.argmin(), difference.argmax(), total.argmax(), difference.argmin()]
            return corners[order].astype(np.float32) if len(set(order)) == 4 else None
    return None


def find_page(gray):
    """The four corners of a bright page on a darker table, or None when the page fills the image.

    Shade changes the brightness of page and table alike, so look for the edge in relative brightness.
    """
    h, w = gray.shape
    small = cv2.resize(gray, (w // 4, h // 4), interpolation=cv2.INTER_AREA)
    small = cv2.GaussianBlur(cv2.dilate(small, np.ones((15, 15), np.uint8)), (0, 0), 2)  # Hides the text.
    edge = np.concatenate([small[0], small[-1], small[:, 0], small[:, -1]])
    small = cv2.copyMakeBorder(small, 20, 20, 20, 20, cv2.BORDER_CONSTANT, value=float(np.median(edge)))  # For a page that reaches the edge.
    level = np.log(small.astype(np.float32) + 1)
    slope = cv2.magnitude(cv2.Sobel(level, cv2.CV_32F, 1, 0), cv2.Sobel(level, cv2.CV_32F, 0, 1))
    if np.percentile(slope, 99.5) < 0.3:
        return None
    flat = (slope < 0.2 * np.percentile(slope, 99.5)).astype(np.uint8)
    _, labels, sizes, _ = cv2.connectedComponentsWithStats(flat, connectivity=4)
    outside = set(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]])) | {0}
    inside = [i for i in range(len(sizes)) if i not in outside and sizes[i][4] > 0.3 * flat.size]
    if not inside:
        return None
    page = (labels == inside[0]).astype(np.uint8)
    corners = four_corners(cv2.findContours(page, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)[0][0])
    return None if corners is None else (corners - 20) * 4


def flatten(gray):
    """Divide by the paper brightness around each pixel, so that shade and faded print even out."""
    small = cv2.resize(gray, None, fx=0.25, fy=0.25, interpolation=cv2.INTER_AREA)
    paper = cv2.GaussianBlur(cv2.medianBlur(cv2.dilate(small, np.ones((5, 5), np.uint8)), 41), (0, 0), 10)
    paper = cv2.resize(paper, gray.shape[::-1], interpolation=cv2.INTER_LINEAR)
    return cv2.divide(gray, np.maximum(paper, 1), scale=255)


def noise_level(gray):
    """Median size of pixel-to-pixel changes, which is near zero on a clean page."""
    return np.median(np.abs(cv2.Laplacian(gray, cv2.CV_32F)))


def tilt(gray):
    """The angle, in degrees, that makes the text lines level: the one with the sharpest row totals."""
    small = 255 - cv2.resize(gray, (WIDTH // 3, HEIGHT // 3), interpolation=cv2.INTER_AREA)
    small = cv2.threshold(small, 0, 255, cv2.THRESH_BINARY + cv2.THRESH_OTSU)[1]
    h, w = small.shape

    def sharpness(angle):
        turned = cv2.warpAffine(small, cv2.getRotationMatrix2D((w / 2, h / 2), angle, 1), (w, h), flags=cv2.INTER_NEAREST)
        return np.square(np.diff(turned.sum(1, dtype=np.float64))).sum()

    best = max(np.arange(-8, 8.1, 0.5), key=sharpness)
    return max(np.arange(best - 0.5, best + 0.51, 0.1), key=sharpness)


def clean(gray):
    h, w = gray.shape
    corners = find_page(gray)
    if corners is None:
        matrix = np.diag([WIDTH / w, HEIGHT / h, 1.0])
    else:
        matrix = cv2.getPerspectiveTransform(corners, np.array([[0, 0], [WIDTH, 0], [WIDTH, HEIGHT], [0, HEIGHT]], np.float32))
    page = cv2.warpPerspective(gray, matrix, (WIDTH, HEIGHT), flags=cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)
    page = flatten(page)
    if noise_level(gray) > 4:
        page = cv2.fastNlMeansDenoising(page, None, h=min(40, 3 * noise_level(page)), templateWindowSize=5, searchWindowSize=11)
    angle = tilt(page)
    if abs(angle) >= 0.2:
        turn = np.vstack([cv2.getRotationMatrix2D((WIDTH / 2, HEIGHT / 2), angle, 1), [0, 0, 1]])
        page = cv2.warpPerspective(page, turn, (WIDTH, HEIGHT), flags=cv2.INTER_CUBIC, borderValue=255)
        matrix = turn @ matrix
    dark, bright = np.percentile(page, (0.5, 50))
    page = np.clip((page - dark) * 255.0 / max(bright - dark, 1), 0, 255).astype(np.uint8)
    return page, matrix


def work(job):
    source, target, to_page = job
    page, matrix = clean(cv2.imread(str(source), cv2.IMREAD_GRAYSCALE))
    cv2.imwrite(str(target), page, [cv2.IMWRITE_PNG_COMPRESSION, 1])
    return (np.array(to_page) @ np.linalg.inv(matrix)).tolist()


if __name__ == "__main__":
    folder, output = Path(sys.argv[1]), Path(sys.argv[2])
    output.mkdir(parents=True, exist_ok=True)
    images = json.loads((folder / "images.json").read_text())
    with Pool(3) as pool:
        moved = pool.map(work, [(folder / name, output / name, image["to_page"]) for name, image in images.items()], chunksize=4)
    for image, to_page in zip(images.values(), moved):
        image["to_page"] = to_page
    (output / "images.json").write_text(json.dumps(images, indent=1))
    shutil.copy(folder / "truth.json", output)
