// A click on a picture opens it large over the page. A second click shows it at full size, when
// the window is smaller than that. Esc, the × or a click outside closes it.
const box = document.createElement('dialog');
box.className = 'zoom';
box.innerHTML = '<button type="button" aria-label="Close">×</button><img alt="">';
document.body.append(box);
const large = box.querySelector('img');

box.addEventListener('click', (event) => {
  if (event.target === large && box.classList.contains('can-grow')) {
    // keep under the pointer the point that was clicked
    const before = large.getBoundingClientRect();
    const x = (event.clientX - before.left) / before.width;
    const y = (event.clientY - before.top) / before.height;
    box.classList.toggle('full');
    box.scrollTo(large.offsetLeft + x * large.offsetWidth - event.clientX, large.offsetTop + y * large.offsetHeight - event.clientY);
  } else {
    box.close();
  }
});

for (const picture of document.querySelectorAll('main img')) {
  const link = document.createElement('a');
  link.className = 'picture';
  link.href = picture.src;
  link.title = 'Enlarge';
  picture.replaceWith(link);
  link.append(picture);
  link.addEventListener('click', (event) => {
    // new tab or window, as with any link
    if (event.ctrlKey || event.metaKey || event.shiftKey) return;
    event.preventDefault();
    large.src = picture.src;
    large.alt = picture.alt;
    box.classList.remove('full');
    box.showModal();
    // small pictures up to twice their size, large ones as much as the window allows
    large.style.setProperty('--most', `${picture.naturalWidth * 2}px`);
    box.classList.toggle('can-grow', picture.naturalWidth > large.offsetWidth * 1.05);
  });
}
